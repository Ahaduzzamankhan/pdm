#![no_main]

use libfuzzer_sys::fuzz_target;

fn assert_covers(ranges: &[download_engine::SegmentRange], total: u64) {
    if total == 0 {
        assert!(ranges.is_empty());
        return;
    }
    assert!(!ranges.is_empty());
    assert_eq!(ranges[0].start, 0);
    assert_eq!(ranges[ranges.len() - 1].end, total - 1);
    for pair in ranges.windows(2) {
        assert_eq!(pair[1].start, pair[0].end + 1);
    }
    for range in ranges {
        assert!(range.start <= range.end);
    }
}

fuzz_target!(|data: &[u8]| {
    if data.len() < 8 {
        return;
    }
    let total = u64::from_le_bytes(data[0..8].try_into().expect("eight bytes"));
    let connections = if data.len() >= 12 {
        u32::from_le_bytes(data[8..12].try_into().expect("four bytes"))
    } else {
        8
    };
    assert_covers(&download_engine::plan(Some(total), connections), total);
    assert_covers(
        &download_engine::plan_for(Some(total), connections, true),
        total,
    );
    assert_covers(
        &download_engine::plan_for(Some(total), connections, false),
        total,
    );
    let capped = total % 1_000_000;
    assert_covers(
        &download_engine::split(capped, (connections % 64) as usize),
        capped,
    );
    assert_eq!(download_engine::plan(None, connections).len(), 1);
});
