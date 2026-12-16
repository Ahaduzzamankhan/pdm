//! Segment planning/progress: disjoint inclusive ranges, one owner writer
//! per slot (plain atomic advance), CAS claiming for dynamic pickup.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

/// Files smaller than this are never split; the overhead is not worth it.
pub const MIN_PARALLEL_BYTES: u64 = 256 * 1024;

/// Largest number of connections a single download may use.
pub const MAX_CONNECTIONS: u32 = 32;

/// Smallest remainder worth splitting for another worker; below this
/// extra request costs more than saves.
pub const MIN_STEAL_BYTES: u64 = 512 * 1024;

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
        if self.end == u64::MAX || self.end < self.start {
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
        if self.end == u64::MAX || self.end < self.start {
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
    if total == 0 {
        return Vec::new();
    }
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

/// Planning: parallel only with advertised Range, enough size; ~8×
/// connections split (≥512KiB) limits slow-range damage, shortens tail.
pub fn plan(total: Option<u64>, connections: u32) -> Vec<SegmentRange> {
    let connections = connections.clamp(1, MAX_CONNECTIONS) as usize;
    match total {
        Some(0) => Vec::new(),
        Some(total) if total >= MIN_PARALLEL_BYTES && connections > 1 => {
            let usable = (total / MIN_PARALLEL_BYTES) as usize;
            let by_size = ((total / (512 * 1024)) as usize).max(connections);
            let parts = (connections * 8).min(by_size).min(usable).max(1);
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

/// Plan with server Range support: non-Range servers get exactly one
/// open-ended segment — only safe shape, no 200 corruption risk.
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
    /// Owner downloads `[start, start+limit)`. Initially the full length;
    /// a steal lowers it so the owner stops where the stealer began.
    pub limit: AtomicU64,
    /// Bytes completed by a stealing worker in `[start+limit, end]`.
    pub stolen_downloaded: AtomicU64,
    /// Whether a stealer already owns this slot's tail.
    pub steal_claimed: AtomicBool,
    /// Whether a hedged duplicate request is already racing this slot's
    /// owner. At most one hedge per slot at a time.
    pub hedged: AtomicBool,
}

impl SegmentSlot {
    fn len(&self) -> u64 {
        if self.end == u64::MAX {
            return 0;
        }
        self.end - self.start + 1
    }

    /// Contiguous bytes from slot start; stolen tail extends prefix only
    /// after owner reached limit, preventing false prefix corrupting resume.
    fn contiguous(&self) -> u64 {
        let len = self.len();
        let downloaded = self.downloaded.load(Ordering::Relaxed);
        if len == 0 {
            return downloaded;
        }
        let limit = self.limit.load(Ordering::Relaxed).min(len);
        if downloaded >= limit {
            (limit + self.stolen_downloaded.load(Ordering::Relaxed)).min(len)
        } else {
            downloaded
        }
    }

    fn is_complete(&self) -> bool {
        self.end != u64::MAX && self.contiguous() >= self.len()
    }

    /// Bytes on disk for slot (owner + stolen tail) regardless contiguity;
    /// progress totals use it, completion needs full prefix.
    fn physical(&self) -> u64 {
        let len = self.len();
        let downloaded = self.downloaded.load(Ordering::Relaxed);
        if len == 0 {
            return downloaded;
        }
        let limit = self.limit.load(Ordering::Relaxed).min(len);
        downloaded.min(limit) + self.stolen_downloaded.load(Ordering::Relaxed)
    }
}

/// A stolen tail range: `[start, end]` inclusive, owned by the stealer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StealClaim {
    pub index: usize,
    pub start: u64,
    pub end: u64,
}

/// Hedged duplicate `[start,end]`: second worker re-downloads parallel to
/// owner; identical bytes/offsets, monotonic merge, first finisher wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HedgeClaim {
    pub index: usize,
    pub start: u64,
    pub end: u64,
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
                    limit: AtomicU64::new(range.len()),
                    stolen_downloaded: AtomicU64::new(0),
                    steal_claimed: AtomicBool::new(false),
                    hedged: AtomicBool::new(false),
                })
                .collect(),
            active: AtomicU32::new(0),
            stream_finished: AtomicBool::new(false),
        }
    }

    /// Rebuild table from persisted progress; clamp out-of-range so
    /// corrupted rows never claim unowned bytes.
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
                        limit: AtomicU64::new(len),
                        stolen_downloaded: AtomicU64::new(0),
                        steal_claimed: AtomicBool::new(false),
                        hedged: AtomicBool::new(false),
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
            if state.start != expected || state.end == u64::MAX || state.end < state.start {
                return false;
            }
            if state.downloaded > state.len() {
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
            let limit = slot.limit.load(Ordering::Relaxed);
            let clamped = if len == 0 {
                value
            } else if limit > 0 {
                value.min(len).min(limit)
            } else {
                value.min(len)
            };
            slot.downloaded.store(clamped, Ordering::Relaxed);
        }
    }

    /// Monotonic slot advance (hedged writers race owner; never backwards),
    /// clamped to owner limit like owner stores.
    pub fn advance_downloaded(&self, index: usize, absolute: u64) {
        if let Some(slot) = self.slots.get(index) {
            let len = slot.len();
            let limit = slot.limit.load(Ordering::Relaxed);
            let clamped = if len == 0 {
                absolute
            } else if limit > 0 {
                absolute.min(len).min(limit)
            } else {
                absolute.min(len)
            };
            slot.downloaded.fetch_max(clamped, Ordering::Relaxed);
        }
    }

    pub fn set_stolen_downloaded(&self, index: usize, value: u64) {
        if let Some(slot) = self.slots.get(index) {
            let len = slot.len();
            let limit = slot.limit.load(Ordering::Relaxed);
            let capacity = len.saturating_sub(limit.min(len));
            slot.stolen_downloaded
                .store(value.min(capacity), Ordering::Relaxed);
        }
    }

    pub fn stolen_downloaded(&self, index: usize) -> u64 {
        self.slots
            .get(index)
            .map(|slot| slot.stolen_downloaded.load(Ordering::Relaxed))
            .unwrap_or(0)
    }

    /// Current owner limit for a slot (`len` until a steal lowers it).
    pub fn slot_limit(&self, index: usize) -> u64 {
        self.slots
            .get(index)
            .map(|slot| slot.limit.load(Ordering::Relaxed))
            .unwrap_or(0)
    }

    /// True when the slot's contiguous prefix covers the whole slot.
    pub fn slot_is_complete(&self, index: usize) -> bool {
        self.slots
            .get(index)
            .map(|slot| slot.is_complete())
            .unwrap_or(true)
    }

    /// Return partially-stolen slot to claim pool: restore owner limit,
    /// forget stolen progress (re-downloaded), clear steal claim or slot
    /// hangs forever.
    pub fn abandon_steal(&self, index: usize) {
        if let Some(slot) = self.slots.get(index) {
            slot.limit.store(slot.len(), Ordering::Relaxed);
            slot.stolen_downloaded.store(0, Ordering::Relaxed);
            slot.steal_claimed.store(false, Ordering::Relaxed);
        }
    }

    pub fn downloaded(&self) -> u64 {
        self.slots.iter().map(|slot| slot.physical()).sum()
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
            // A stolen slot's tail belongs to the stealer; re-claiming it
            // as a fresh owner range would double-write the same bytes.
            if slot.steal_claimed.load(Ordering::Relaxed) {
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

    /// Pending unowned slots; adaptive controller checks whether new
    /// worker finds work immediately.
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
        self.slots.iter().all(|slot| {
            slot.downloaded.load(Ordering::Relaxed) == 0
                && slot.stolen_downloaded.load(Ordering::Relaxed) == 0
        })
    }

    /// Split largest stealable remainder into new worker; owner keeps
    /// lowered-limit range (disjoint). None without MIN_STEAL_BYTES unclaimed tail.
    pub fn try_steal(&self) -> Option<StealClaim> {
        let mut best: Option<(usize, u64)> = None;
        for (index, slot) in self.slots.iter().enumerate() {
            if slot.steal_claimed.load(Ordering::Acquire) || slot.end == u64::MAX {
                continue;
            }
            let remaining = slot
                .limit
                .load(Ordering::Relaxed)
                .saturating_sub(slot.downloaded.load(Ordering::Relaxed));
            if remaining >= MIN_STEAL_BYTES && best.is_none_or(|(_, current)| remaining > current) {
                best = Some((index, remaining));
            }
        }
        let (index, _) = best?;
        let slot = &self.slots[index];
        if slot
            .steal_claimed
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed)
            .is_err()
        {
            return None;
        }
        loop {
            let limit = slot.limit.load(Ordering::Relaxed);
            let current = slot.downloaded.load(Ordering::Relaxed);
            let remaining = limit.saturating_sub(current);
            if remaining < MIN_STEAL_BYTES {
                slot.steal_claimed.store(false, Ordering::Relaxed);
                return None;
            }
            let new_limit = current + remaining / 2;
            if slot
                .limit
                .compare_exchange(limit, new_limit, Ordering::AcqRel, Ordering::Relaxed)
                .is_ok()
            {
                return Some(StealClaim {
                    index,
                    start: slot.start + new_limit,
                    end: slot.start + limit - 1,
                });
            }
        }
    }

    /// Claim hedged duplicate of largest in-flight remainder: idle worker
    /// races slowest segment; first finisher wins. None if all hedged/complete/tiny.
    pub fn try_hedge(&self) -> Option<HedgeClaim> {
        let mut best: Option<(usize, u64)> = None;
        for (index, slot) in self.slots.iter().enumerate() {
            if slot.hedged.load(Ordering::Relaxed) || slot.end == u64::MAX {
                continue;
            }
            // Only segments with a live owner can be raced.
            if self.owners[index].load(Ordering::Relaxed) == 0 {
                continue;
            }
            if slot.is_complete() {
                continue;
            }
            let remaining = slot
                .limit
                .load(Ordering::Relaxed)
                .saturating_sub(slot.downloaded.load(Ordering::Relaxed));
            if remaining >= MIN_STEAL_BYTES && best.is_none_or(|(_, current)| remaining > current) {
                best = Some((index, remaining));
            }
        }
        let (index, _) = best?;
        let slot = &self.slots[index];
        if slot
            .hedged
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed)
            .is_err()
        {
            return None;
        }
        // Snapshot owner limit consistently; if steal lowers it mid-look,
        // recompute so hedge never crosses seam.
        for _ in 0..8 {
            let limit = slot.limit.load(Ordering::Relaxed);
            let current = slot.downloaded.load(Ordering::Relaxed);
            let remaining = limit.saturating_sub(current);
            if remaining < MIN_STEAL_BYTES {
                slot.hedged.store(false, Ordering::Relaxed);
                return None;
            }
            let end = slot.start + limit - 1;
            if slot.limit.load(Ordering::Relaxed) == limit {
                return Some(HedgeClaim {
                    index,
                    start: slot.start,
                    end,
                });
            }
        }
        slot.hedged.store(false, Ordering::Relaxed);
        None
    }

    /// Allow a slot to be hedged again (e.g. after a hedge worker stops).
    pub fn release_hedge(&self, index: usize) {
        if let Some(slot) = self.slots.get(index) {
            slot.hedged.store(false, Ordering::Relaxed);
        }
    }

    pub fn states(&self) -> Vec<SegmentState> {
        let mut states = Vec::with_capacity(self.slots.len());
        for slot in &self.slots {
            let len = slot.len();
            let limit = slot.limit.load(Ordering::Relaxed);
            if slot.steal_claimed.load(Ordering::Relaxed) && len > 0 && limit > 0 && limit < len {
                // Persist a stolen slot as two ranges so a resume never
                // assumes bytes across the owner/stealer seam.
                states.push(SegmentState {
                    index: states.len() as u32,
                    start: slot.start,
                    end: slot.start + limit - 1,
                    downloaded: slot.downloaded.load(Ordering::Relaxed).min(limit),
                });
                states.push(SegmentState {
                    index: states.len() as u32,
                    start: slot.start + limit,
                    end: slot.end,
                    downloaded: slot
                        .stolen_downloaded
                        .load(Ordering::Relaxed)
                        .min(len - limit),
                });
            } else {
                states.push(SegmentState {
                    index: states.len() as u32,
                    start: slot.start,
                    end: slot.end,
                    downloaded: slot.contiguous(),
                });
            }
        }
        states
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
    fn split_of_empty_resource_is_empty() {
        assert!(split(0, 4).is_empty());
        assert!(split(0, 1).is_empty());
    }

    #[test]
    fn inverted_range_has_zero_length() {
        let range = SegmentRange { start: 10, end: 5 };
        assert_eq!(range.len(), 0);
        let state = SegmentState {
            index: 0,
            start: 10,
            end: 5,
            downloaded: 0,
        };
        assert_eq!(state.len(), 0);
    }

    #[test]
    fn covers_total_rejects_overclaimed_and_inverted_rows() {
        let overclaimed = vec![SegmentState {
            index: 0,
            start: 0,
            end: 99,
            downloaded: 101,
        }];
        assert!(!SegmentTable::covers_total(&overclaimed, Some(100)));
        let inverted = vec![
            SegmentState {
                index: 0,
                start: 0,
                end: 99,
                downloaded: 0,
            },
            SegmentState {
                index: 1,
                start: 100,
                end: 50,
                downloaded: 0,
            },
        ];
        assert!(!SegmentTable::covers_total(&inverted, Some(100)));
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
        // 8 MiB at ~512 KiB/segment: more segments than connections so
        // fast finishers claim more ranges.
        let ranges = plan(Some(8 * 1024 * 1024), 6);
        assert_eq!(ranges.len(), 16);
        // Ranges still cover the file exactly.
        let mut expected_start = 0;
        for range in &ranges {
            assert_eq!(range.start, expected_start);
            expected_start = range.end + 1;
        }
        assert_eq!(expected_start, 8 * 1024 * 1024);

        // Large files subdivide to about 8x the connection count.
        let ranges = plan(Some(256 * 1024 * 1024), 8);
        assert_eq!(ranges.len(), 64);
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
        // Subdivided beyond the connection count (~512 KiB segments), but
        // still an exact partition of the file.
        assert_eq!(ranges.len(), 16);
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
    fn steal_splits_largest_remaining_tail() {
        let total = 4 * 1024 * 1024;
        let table = SegmentTable::new(&split(total, 2), Some(total));
        table.set_downloaded(0, 512 * 1024);
        table.set_downloaded(1, 1024 * 1024);

        // Slot 1 has 1 MiB left; slot 0 has 1.5 MiB left: slot 0 splits.
        let claim = table.try_steal().expect("a steal is available");
        assert_eq!(claim.index, 0);
        assert_eq!(claim.end, 2 * 1024 * 1024 - 1);
        assert!(claim.start > 512 * 1024 && claim.start < 2 * 1024 * 1024);

        // Only one stealer per slot; slot 1 can still be stolen.
        let second = table.try_steal().expect("second slot can be stolen");
        assert_eq!(second.index, 1);
        assert!(table.try_steal().is_none());

        // Persisted states split stolen slots into two covering ranges.
        let states = table.states();
        assert_eq!(states.len(), 4);
        assert!(SegmentTable::covers_total(&states, Some(total)));
    }

    #[test]
    fn abandoned_steal_returns_slot_to_claim_pool() {
        let total = 4 * 1024 * 1024;
        let table = SegmentTable::new(&split(total, 2), Some(total));
        let claim = table.try_steal().expect("steal available");
        let limit = table.slot_limit(claim.index);
        table.set_downloaded(claim.index, limit);
        table.set_stolen_downloaded(claim.index, 1024);

        // While the steal is claimed the slot cannot be re-claimed.
        assert!(table.claim_next(99).is_none_or(|i| i != claim.index));

        table.abandon_steal(claim.index);

        // Slot whole again: full limit, no stolen progress, claimable
        // instead of hanging forever.
        assert_eq!(table.slot_limit(claim.index), 2 * 1024 * 1024);
        assert_eq!(table.stolen_downloaded(claim.index), 0);
        assert!(!table.slot_is_complete(claim.index));
        let reclaimed = (0..table.len())
            .filter_map(|_| table.claim_next(7))
            .collect::<Vec<_>>();
        assert!(reclaimed.contains(&claim.index));
    }

    #[test]
    fn stolen_slot_completes_only_when_both_sides_finish() {
        let total = 4 * 1024 * 1024;
        let table = SegmentTable::new(&split(total, 2), Some(total));
        let claim = table.try_steal().expect("steal available");
        let limit = table.slot_limit(claim.index);
        assert!(limit > 0 && limit < 2 * 1024 * 1024);
        assert!(!table.slot(claim.index).is_complete());

        // Owner finishes its half, stealer finishes the tail.
        table.set_downloaded(claim.index, limit);
        table.set_stolen_downloaded(claim.index, 2 * 1024 * 1024 - limit);
        assert!(table.slot(claim.index).is_complete());
        assert_eq!(table.downloaded(), 2 * 1024 * 1024);
    }

    #[test]
    fn hedge_claims_largest_inflight_remainder_once() {
        let total = 4 * 1024 * 1024;
        let table = SegmentTable::new(&split(total, 2), Some(total));
        assert_eq!(table.claim_next(1), Some(0));
        assert_eq!(table.claim_next(2), Some(1));
        table.set_downloaded(0, 512 * 1024);
        table.set_downloaded(1, 1024 * 1024);

        // Slot0 1.5MiB left, slot1 1MiB: slot0 hedged across owner range
        // (hedge resumes from owner offset).
        let claim = table.try_hedge().expect("hedge available");
        assert_eq!(claim.index, 0);
        assert_eq!(claim.start, 0);
        assert_eq!(claim.end, 2 * 1024 * 1024 - 1);

        // One hedge per slot at a time; slot1 still hedgeable, then all
        // in-flight taken and hedging reports none.
        let second = table.try_hedge().expect("second slot hedgeable");
        assert_eq!(second.index, 1);
        assert!(table.try_hedge().is_none());

        // Releasing a hedge makes the slot hedgeable again.
        table.release_hedge(0);
        let again = table.try_hedge().expect("slot 0 hedgeable again");
        assert_eq!(again.index, 0);
    }

    #[test]
    fn hedge_skips_unowned_complete_and_tiny_remainders() {
        let total = 4 * 1024 * 1024;
        let table = SegmentTable::new(&split(total, 2), Some(total));
        // Nothing owned yet: nothing to race.
        assert!(table.try_hedge().is_none());

        assert_eq!(table.claim_next(1), Some(0));
        // Owner has < MIN_STEAL_BYTES left: not worth a duplicate request.
        table.set_downloaded(0, 2 * 1024 * 1024 - 1024);
        assert!(table.try_hedge().is_none());

        // Completed slots are never hedged.
        table.set_downloaded(0, 2 * 1024 * 1024);
        assert!(table.try_hedge().is_none());
    }

    #[test]
    fn advance_downloaded_is_monotonic_and_clamped() {
        let table = SegmentTable::new(&split(1000, 2), Some(1000));
        table.advance_downloaded(0, 300);
        assert_eq!(table.slot(0).downloaded.load(Ordering::Relaxed), 300);
        // A slower racing writer never moves progress backwards.
        table.advance_downloaded(0, 100);
        assert_eq!(table.slot(0).downloaded.load(Ordering::Relaxed), 300);
        // Clamped to the slot length (owner limit == length here).
        table.advance_downloaded(0, 999_999);
        assert_eq!(table.slot(0).downloaded.load(Ordering::Relaxed), 500);
        assert!(table.slot_is_complete(0));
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
