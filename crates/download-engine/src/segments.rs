//! Segment planning and live per-segment progress accounting.
//!
//! A download is described by a set of disjoint inclusive byte ranges. Each
//! range is owned by exactly one worker at a time, so every slot has a single
//! writer and can be advanced with a plain atomic store (no read-modify-write
//! races). Ownership is claimed with a compare-and-swap, which lets workers
//! pick up work dynamically instead of being pinned to a fixed range.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

/// Files smaller than this are never split; the overhead is not worth it.
pub const MIN_PARALLEL_BYTES: u64 = 256 * 1024;

/// Largest number of connections a single download may use.
pub const MAX_CONNECTIONS: u32 = 16;

/// Smallest number of connections an adaptive download keeps open.
pub const MIN_CONNECTIONS: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SegmentRange {
    pub start: u64,
    /// Inclusive end offset.
    pub end: u64,
}

impl SegmentRange {
    pub fn len(&self) -> u64 {
        if self.end == u64::MAX {
            return 0;
        }
        self.end - self.start + 1
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Persistent segment progress, stored per row in the database.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SegmentState {
    pub index: u32,
    pub start: u64,
    pub end: u64,
    pub downloaded: u64,
}

impl SegmentState {
    pub fn len(&self) -> u64 {
        if self.end == u64::MAX {
            return 0;
        }
        self.end - self.start + 1
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn is_complete(&self) -> bool {
        self.end != u64::MAX && self.downloaded >= self.len()
    }
}

/// Split `total` bytes into `parts` contiguous ranges. The ranges always cover
/// the whole file with no gaps and no overlap.
pub fn split(total: u64, parts: usize) -> Vec<SegmentRange> {
    let parts = parts.max(1) as u64;
    let parts = parts.min(total.max(1));
    let chunk = total / parts;
    let remainder = total % parts;
    let mut ranges = Vec::with_capacity(parts as usize);
    let mut offset = 0u64;
    for i in 0..parts {
        let size = chunk + if i < remainder { 1 } else { 0 };
        if size == 0 {
            continue;
        }
        ranges.push(SegmentRange {
            start: offset,
            end: offset + size - 1,
        });
        offset += size;
    }
    if ranges.is_empty() {
        ranges.push(SegmentRange {
            start: 0,
            end: total.saturating_sub(1),
        });
    }
    ranges
}

/// Decide how to fetch a resource. Parallel downloads are only used when the
/// server advertised range support and the resource is large enough.
///
/// The file is split into roughly four times as many segments as there are
/// connections (segment size at least ~1 MiB). Workers claim segments
/// dynamically, so a fast worker picks up more ranges while a slow range
/// only holds back its own small slice instead of capping the whole
/// transfer at one connection's speed for a quarter of the file.
pub fn plan(total: Option<u64>, connections: u32) -> Vec<SegmentRange> {
    let connections = connections.clamp(1, MAX_CONNECTIONS) as usize;
    match total {
        Some(0) => Vec::new(),
        Some(total) if total >= MIN_PARALLEL_BYTES && connections > 1 => {
            let usable = (total / MIN_PARALLEL_BYTES) as usize;
            let by_size = ((total / (1024 * 1024)) as usize).max(connections);
            let parts = (connections * 4).min(by_size).min(usable).max(1);
            split(total, parts)
        }
        Some(total) => vec![SegmentRange {
            start: 0,
            end: total.saturating_sub(1),
        }],
        None => vec![SegmentRange {
            start: 0,
            end: u64::MAX,
        }],
    }
}

/// Plan a transfer with the server's range support taken into account.
///
/// A server that does not honour `Range` gets exactly one open-ended segment:
/// one request, one writer, no finite ranges that a `200` response could
/// corrupt. This is the only safe shape for such a server.
pub fn plan_for(total: Option<u64>, connections: u32, supports_ranges: bool) -> Vec<SegmentRange> {
    if supports_ranges {
        return plan(total, connections);
    }
    match total {
        Some(0) => Vec::new(),
        Some(total) => vec![SegmentRange {
            start: 0,
            end: total.saturating_sub(1),
        }],
        None => vec![SegmentRange {
            start: 0,
            end: u64::MAX,
        }],
    }
}

pub struct SegmentSlot {
    pub index: u32,
    pub start: u64,
    pub end: u64,
    pub downloaded: AtomicU64,
}

impl SegmentSlot {
    fn len(&self) -> u64 {
        if self.end == u64::MAX {
            return 0;
        }
        self.end - self.start + 1
    }

    fn is_complete(&self) -> bool {
        self.end != u64::MAX && self.downloaded.load(Ordering::Relaxed) >= self.len()
    }
}

/// Shared, lock-free view of a download's progress.
pub struct SegmentTable {
    total: Option<u64>,
    slots: Vec<SegmentSlot>,
    /// Worker id + 1 that currently owns a slot; 0 means free.
    owners: Vec<AtomicU32>,
    active: AtomicU32,
    stream_finished: AtomicBool,
}

impl SegmentTable {
    pub fn new(ranges: &[SegmentRange], total: Option<u64>) -> Self {
        Self {
            total,
            owners: ranges.iter().map(|_| AtomicU32::new(0)).collect(),
            slots: ranges
                .iter()
                .enumerate()
                .map(|(index, range)| SegmentSlot {
                    index: index as u32,
                    start: range.start,
                    end: range.end,
                    downloaded: AtomicU64::new(0),
                })
                .collect(),
            active: AtomicU32::new(0),
            stream_finished: AtomicBool::new(false),
        }
    }

    /// Rebuild a table from persisted progress. Out-of-range values are clamped
    /// so a corrupted database row can never ask for bytes it does not own.
    pub fn from_states(states: &[SegmentState], total: Option<u64>) -> Self {
        Self {
            total,
            owners: states.iter().map(|_| AtomicU32::new(0)).collect(),
            slots: states
                .iter()
                .enumerate()
                .map(|(index, state)| {
                    let len = state.len();
                    SegmentSlot {
                        index: index as u32,
                        start: state.start,
                        end: state.end,
                        downloaded: AtomicU64::new(state.downloaded.min(len)),
                    }
                })
                .collect(),
            active: AtomicU32::new(0),
            stream_finished: AtomicBool::new(false),
        }
    }

    /// True when the persisted segments describe the whole resource exactly.
    pub fn covers_total(states: &[SegmentState], total: Option<u64>) -> bool {
        let Some(total) = total else {
            return false;
        };
        if states.is_empty() {
            return false;
        }
        let mut expected = 0u64;
        for state in states {
            if state.start != expected || state.end == u64::MAX {
                return false;
            }
            expected = state.end + 1;
        }
        expected == total
    }

    pub fn total(&self) -> Option<u64> {
        self.total
    }

    pub fn set_total(&mut self, total: Option<u64>) {
        self.total = total;
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub fn slot(&self, index: usize) -> &SegmentSlot {
        &self.slots[index]
    }

    pub fn set_downloaded(&self, index: usize, value: u64) {
        if let Some(slot) = self.slots.get(index) {
            let len = slot.len();
            let clamped = if len == 0 { value } else { value.min(len) };
            slot.downloaded.store(clamped, Ordering::Relaxed);
        }
    }

    pub fn downloaded(&self) -> u64 {
        self.slots
            .iter()
            .map(|slot| slot.downloaded.load(Ordering::Relaxed))
            .sum()
    }

    pub fn mark_stream_finished(&self) {
        self.stream_finished.store(true, Ordering::SeqCst);
    }

    pub fn is_complete(&self) -> bool {
        if self.slots.is_empty() {
            // An empty resource is complete as soon as it exists.
            return self.total == Some(0);
        }
        if self.total.is_none() {
            return self.stream_finished.load(Ordering::SeqCst);
        }
        self.slots.iter().all(|slot| slot.is_complete())
    }

    /// Claim the next unfinished slot for `worker`. Returns `None` when every
    /// slot is complete or already owned by another worker.
    pub fn claim_next(&self, worker: u32) -> Option<usize> {
        // An open-ended stream is finished when the server closes the body;
        // re-claiming it would append the file to itself.
        if self.stream_finished.load(Ordering::SeqCst) {
            return None;
        }
        for (index, slot) in self.slots.iter().enumerate() {
            if slot.is_complete() {
                continue;
            }
            if self.owners[index]
                .compare_exchange(0, worker, Ordering::AcqRel, Ordering::Relaxed)
                .is_ok()
            {
                self.active.fetch_add(1, Ordering::AcqRel);
                return Some(index);
            }
        }
        None
    }

    /// Give a slot back so another worker may continue it.
    pub fn release(&self, index: usize) {
        if let Some(owner) = self.owners.get(index) {
            if owner.swap(0, Ordering::AcqRel) != 0 {
                self.active.fetch_sub(1, Ordering::AcqRel);
            }
        }
    }

    /// Number of workers that currently own a slot.
    pub fn active_workers(&self) -> u32 {
        self.active.load(Ordering::Relaxed)
    }

    /// Kept for callers that report "connections"; it is the live worker count.
    pub fn active_connections(&self) -> u32 {
        self.active_workers()
    }

    /// Pending slots that no worker owns right now. The adaptive controller
    /// uses this to know whether a new worker would find work at once.
    pub fn unclaimed(&self) -> u32 {
        self.slots
            .iter()
            .enumerate()
            .filter(|(index, slot)| {
                !slot.is_complete() && self.owners[*index].load(Ordering::Relaxed) == 0
            })
            .count() as u32
    }

    /// True while at least one slot still needs bytes.
    pub fn has_pending(&self) -> bool {
        if self.total.is_none() && self.stream_finished.load(Ordering::SeqCst) {
            return false;
        }
        self.slots.iter().any(|slot| !slot.is_complete())
    }

    /// Slots with nothing downloaded yet; used to decide whether a stale
    /// partial file may be truncated.
    pub fn is_untouched(&self) -> bool {
        self.slots
            .iter()
            .all(|slot| slot.downloaded.load(Ordering::Relaxed) == 0)
    }

    pub fn states(&self) -> Vec<SegmentState> {
        self.slots
            .iter()
            .map(|slot| SegmentState {
                index: slot.index,
                start: slot.start,
                end: slot.end,
                downloaded: slot.downloaded.load(Ordering::Relaxed),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_covers_every_byte_without_overlap() {
        for (total, parts) in [(10u64, 3usize), (1024 * 1024, 8), (5, 8), (1, 4)] {
            let ranges = split(total, parts);
            assert_eq!(ranges[0].start, 0);
            let mut next = 0;
            for range in &ranges {
                assert_eq!(range.start, next);
                assert!(range.end >= range.start);
                next = range.end + 1;
            }
            assert_eq!(next, total);
        }
    }

    #[test]
    fn small_files_use_a_single_connection() {
        let ranges = plan(Some(1024), 8);
        assert_eq!(ranges.len(), 1);
        assert_eq!(
            ranges[0],
            SegmentRange {
                start: 0,
                end: 1023
            }
        );
    }

    #[test]
    fn empty_resource_needs_no_segments() {
        let ranges = plan(Some(0), 8);
        assert!(ranges.is_empty());
        let table = SegmentTable::new(&ranges, Some(0));
        assert!(table.is_complete());
        assert_eq!(table.downloaded(), 0);
    }

    #[test]
    fn unknown_size_uses_one_open_range() {
        let ranges = plan(None, 8);
        assert_eq!(ranges.len(), 1);
        assert_eq!(ranges[0].end, u64::MAX);
    }

    #[test]
    fn parallel_plan_subdivides_for_load_balancing() {
        // 8 MiB at ~1 MiB per segment: more segments than connections so
        // workers can claim additional ranges as fast ones finish.
        let ranges = plan(Some(8 * 1024 * 1024), 6);
        assert_eq!(ranges.len(), 8);
        // Ranges still cover the file exactly.
        let mut expected_start = 0;
        for range in &ranges {
            assert_eq!(range.start, expected_start);
            expected_start = range.end + 1;
        }
        assert_eq!(expected_start, 8 * 1024 * 1024);

        // Large files subdivide to about 4x the connection count.
        let ranges = plan(Some(256 * 1024 * 1024), 8);
        assert_eq!(ranges.len(), 32);
    }

    #[test]
    fn no_range_server_never_gets_finite_segments() {
        let total = 8 * 1024 * 1024;
        let ranges = plan_for(Some(total), 8, false);
        assert_eq!(ranges.len(), 1);
        assert_eq!(
            ranges[0],
            SegmentRange {
                start: 0,
                end: total - 1
            }
        );

        let unknown = plan_for(None, 8, false);
        assert_eq!(unknown.len(), 1);
        assert_eq!(unknown[0].end, u64::MAX);
    }

    #[test]
    fn range_server_still_splits() {
        let ranges = plan_for(Some(8 * 1024 * 1024), 4, true);
        // Subdivided beyond the connection count (~1 MiB segments), but
        // still an exact partition of the file.
        assert_eq!(ranges.len(), 8);
        let mut expected_start = 0;
        for range in &ranges {
            assert_eq!(range.start, expected_start);
            expected_start = range.end + 1;
        }
        assert_eq!(expected_start, 8 * 1024 * 1024);
    }

    #[test]
    fn progress_is_clamped_to_segment_length() {
        let table = SegmentTable::new(&split(1000, 2), Some(1000));
        table.set_downloaded(0, 999_999);
        assert_eq!(table.slot(0).downloaded.load(Ordering::Relaxed), 500);
        assert!(!table.is_complete());
    }

    #[test]
    fn resumed_state_covering_total_is_valid() {
        let states = vec![
            SegmentState {
                index: 0,
                start: 0,
                end: 499,
                downloaded: 10,
            },
            SegmentState {
                index: 1,
                start: 500,
                end: 999,
                downloaded: 0,
            },
        ];
        assert!(SegmentTable::covers_total(&states, Some(1000)));
        assert!(!SegmentTable::covers_total(&states, Some(1001)));
        assert!(!SegmentTable::covers_total(&states, None));
    }

    #[test]
    fn a_slot_has_exactly_one_owner() {
        let table = SegmentTable::new(&split(1000, 2), Some(1000));
        let first = table.claim_next(1).expect("first slot");
        assert_eq!(table.active_workers(), 1);
        assert_eq!(table.claim_next(2), Some(1));
        assert_eq!(table.claim_next(3), None);
        assert_eq!(table.active_workers(), 2);

        table.release(first);
        assert_eq!(table.active_workers(), 1);
        assert_eq!(table.claim_next(3), Some(first));
    }

    #[test]
    fn unclaimed_ignores_owned_and_finished_slots() {
        let table = SegmentTable::new(&split(1000, 4), Some(1000));
        assert_eq!(table.unclaimed(), 4);
        let first = table.claim_next(1).expect("first slot");
        assert_eq!(table.unclaimed(), 3);
        table.release(first);
        assert_eq!(table.unclaimed(), 4);
        table.set_downloaded(first, table.slot(first).len());
        assert_eq!(table.unclaimed(), 3);
    }

    #[test]
    fn completed_slots_are_never_claimed_again() {
        let table = SegmentTable::new(&split(1000, 2), Some(1000));
        table.set_downloaded(0, 500);
        assert_eq!(table.claim_next(1), Some(1));
        table.set_downloaded(1, 500);
        assert!(!table.has_pending());
        assert!(table.is_complete());
    }
}
