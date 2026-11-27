//! (From crossducking/RAZDA4A-XEN, GPL-3.0-or-later.) `VICTORY_WC_STATS=1`:
//! how much of what shaders wrote and was copied back into title memory lies
//! in memory the title asked for as write-combined or uncached, which the
//! console's CPU writes but does not read back. RAZDA4A measured all of its
//! copy-back there (46 MB a frame); if so here too, those copies could stay
//! on our side. XMem reports every protection the title asks for
//! ([`title_memory_protection`]); copies are counted by the title address
//! they start at, against the newest protection asked for there.
//!
//! Off, every call returns at once. On, a copy costs a read lock and a map
//! lookup, and a line is logged every five seconds.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, RwLock};
use std::time::Instant;

/// Kinds of title memory, by what the title asked for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub(crate) enum Kind {
    /// No protection was ever noted there.
    Unknown = 0,
    /// Cached for the CPU (no write-combining or uncached bit).
    Cached = 1,
    /// The console's write-combined bit (0x400).
    WriteCombined = 2,
    /// The console's uncached bit (0x200).
    Uncached = 3,
}

const KINDS: usize = 4;
const NAMES: [&str; KINDS] = ["unknown", "cached", "write-combined", "uncached"];

const UNCACHED: u32 = 0x200;
const WRITE_COMBINED: u32 = 0x400;

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_WC_STATS").is_some_and(|v| v == "1") || no_back())
}

/// `VICTORY_WC_NO_BACK=1` (off by default; from RAZDA4A-XEN): what shaders
/// write into title memory the title asked for as write-combined, in ranges
/// of 64 KiB or more, is not declared: no snapshot, no compare, nothing
/// copied back. Our host copy keeps it, as a PC title keeps what its GPU
/// writes; the console's CPU does not read such memory back (test23: 94%
/// of the copy-back went there). Only for copies known to be write-watched:
/// pages the CPU writes still go up at their refresh, and its newer bytes
/// win. Smaller ranges are copied back as before (the few results the
/// title's CPU does read are small).
pub(crate) fn no_back() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_WC_NO_BACK").is_some_and(|v| v == "1"))
}

/// Ranges of 64 KiB and more: those left on our side.
const NO_BACK_MIN: usize = 64 << 10;

/// Declarations left out ([`skip_back`]) and their bytes; then write-combined
/// ones kept because the copy was not known to be watched, and their bytes.
static SKIPPED: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

/// Whether shaders' writes to `[address, address + len)` stay on our side
/// ([`no_back`]): all of it in write-combined title memory, not small, and
/// its copy known to be write-watched.
pub(crate) fn skip_back(address: usize, len: usize, watched: bool) -> bool {
    if !no_back() || len < NO_BACK_MIN {
        return false;
    }
    if !wc_both_ends(address, len) {
        return false;
    }
    if !watched {
        SKIPPED[2].fetch_add(1, Ordering::Relaxed);
        SKIPPED[3].fetch_add(len as u64, Ordering::Relaxed);
        return false;
    }
    SKIPPED[0].fetch_add(1, Ordering::Relaxed);
    SKIPPED[1].fetch_add(len as u64, Ordering::Relaxed);
    log_now_and_then();
    true
}

/// Start of a range -> (end, kind); ranges never overlap.
fn ranges() -> &'static RwLock<BTreeMap<usize, (usize, Kind)>> {
    static RANGES: OnceLock<RwLock<BTreeMap<usize, (usize, Kind)>>> = OnceLock::new();
    RANGES.get_or_init(|| RwLock::new(BTreeMap::new()))
}

fn kind_of_protection(protect: u32) -> Kind {
    if protect & WRITE_COMBINED != 0 {
        Kind::WriteCombined
    } else if protect & UNCACHED != 0 {
        Kind::Uncached
    } else {
        Kind::Cached
    }
}

/// The title asked for `[at, at + len)` with the console's `protect`: the
/// newest word on that range.
pub fn title_memory_protection(at: usize, len: usize, protect: u32) {
    if !on() || at == 0 || len == 0 {
        return;
    }
    insert(
        &mut ranges().write().unwrap_or_else(|e| e.into_inner()),
        at,
        at.saturating_add(len),
        kind_of_protection(protect),
    );
}

/// Puts `[from, to)` as `kind`, cutting what it overlaps.
fn insert(map: &mut BTreeMap<usize, (usize, Kind)>, from: usize, to: usize, kind: Kind) {
    if let Some((&start, &(end, k))) = map.range(..from).next_back()
        && end > from
    {
        map.insert(start, (from, k));
        if end > to {
            map.insert(to, (end, k));
        }
    }
    let inside: Vec<usize> = map.range(from..to).map(|(&s, _)| s).collect();
    for start in inside {
        if let Some((end, k)) = map.remove(&start)
            && end > to
        {
            map.insert(to, (end, k));
        }
    }
    map.insert(from, (to, kind));
}

/// Whether `[address, address + len)` starts and ends in write-combined memory.
fn wc_both_ends(address: usize, len: usize) -> bool {
    len > 0 && kind(address) == Kind::WriteCombined && kind(address + len - 1) == Kind::WriteCombined
}

pub(crate) fn kind(address: usize) -> Kind {
    let map = ranges().read().unwrap_or_else(|e| e.into_inner());
    match map.range(..=address).next_back() {
        Some((_, &(end, k))) if address < end => k,
        _ => Kind::Unknown,
    }
}

/// Bytes put back into title memory from what shaders wrote, by kind; and
/// of the write-combined ones, those in ranges of 64 KiB or more.
static BACK: [AtomicU64; KINDS + 1] = [const { AtomicU64::new(0) }; KINDS + 1];

/// `bytes` were put back into title memory at `address` (a range of `len`).
pub(crate) fn back(address: usize, len: usize, bytes: u64) {
    if !on() || bytes == 0 {
        return;
    }
    let k = kind(address);
    BACK[k as usize].fetch_add(bytes, Ordering::Relaxed);
    if k == Kind::WriteCombined && len >= 64 << 10 {
        BACK[KINDS].fetch_add(bytes, Ordering::Relaxed);
    }
    log_now_and_then();
}

/// A line every five seconds: MB a second copied back, by kind.
fn log_now_and_then() {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let secs = {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let Some(then) = *last else {
            *last = Some(now);
            return;
        };
        let secs = now.duration_since(then).as_secs_f64();
        if secs < 5.0 {
            return;
        }
        *last = Some(now);
        secs
    };
    let mb = |i: usize| BACK[i].swap(0, Ordering::Relaxed) as f64 / 1e6 / secs;
    let by_kind: Vec<String> = (0..KINDS).map(|i| format!("{} {:.1}", NAMES[i], mb(i))).collect();
    let wc_big = mb(KINDS);
    let mut noted = [0u64; KINDS];
    for (start, (end, k)) in ranges().read().unwrap_or_else(|e| e.into_inner()).iter() {
        noted[*k as usize] += (end - start) as u64;
    }
    tracing::info!(
        "copied back into title memory by what the title asked for (VICTORY_WC_STATS), MB a second: {}; \
         of write-combined, in ranges of 64 KiB or more: {wc_big:.1}; noted so far: {}",
        by_kind.join(", "),
        (1..KINDS).map(|i| format!("{} {} MB", NAMES[i], noted[i] >> 20)).collect::<Vec<_>>().join(", ")
    );
    if no_back() {
        let take = |i: usize| SKIPPED[i].swap(0, Ordering::Relaxed) as f64 / secs;
        let (n, mb, kept, kept_mb) = (take(0), take(1) / 1e6, take(2), take(3) / 1e6);
        tracing::info!(
            "shaders' writes into write-combined title memory left on our side (VICTORY_WC_NO_BACK), a second: \
             {n:.0} declarations, {mb:.1} MB declared; kept as before, the copy not known to be watched: \
             {kept:.0}, {kept_mb:.1} MB"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_protection_wins_and_cuts_older_ranges() {
        let mut map = BTreeMap::new();
        insert(&mut map, 0x1000, 0x9000, Kind::Cached);
        insert(&mut map, 0x3000, 0x5000, Kind::WriteCombined);
        let got: Vec<_> = map.iter().map(|(&s, &(e, k))| (s, e, k)).collect();
        assert_eq!(
            got,
            [(0x1000, 0x3000, Kind::Cached), (0x3000, 0x5000, Kind::WriteCombined), (0x5000, 0x9000, Kind::Cached)]
        );
        insert(&mut map, 0x2000, 0x6000, Kind::Uncached);
        let got: Vec<_> = map.iter().map(|(&s, &(e, k))| (s, e, k)).collect();
        assert_eq!(got, [(0x1000, 0x2000, Kind::Cached), (0x2000, 0x6000, Kind::Uncached), (0x6000, 0x9000, Kind::Cached)]);
    }

    /// Only ranges wholly in write-combined memory count (the global map,
    /// at addresses no title uses in tests).
    #[test]
    fn only_wholly_write_combined_ranges_are_left_on_our_side() {
        let base = 0x7f00_0000_0000usize;
        insert(&mut ranges().write().unwrap(), base, base + 0x20000, Kind::WriteCombined);
        insert(&mut ranges().write().unwrap(), base + 0x20000, base + 0x40000, Kind::Cached);
        assert!(wc_both_ends(base, 0x20000));
        assert!(!wc_both_ends(base + 0x10000, 0x20000), "ends in cached memory");
        assert!(!wc_both_ends(base + 0x30000, 0x1000));
        assert!(!wc_both_ends(base, 0));
    }

    #[test]
    fn protection_bits_pick_the_kind() {
        assert_eq!(kind_of_protection(0x2404), Kind::WriteCombined);
        assert_eq!(kind_of_protection(0x2204), Kind::Uncached);
        assert_eq!(kind_of_protection(0x22004), Kind::Cached);
    }
}
