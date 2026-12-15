//! What the title read of its files while the world loaded, read ahead at the
//! next start: the loading screen reads thousands of small pieces all over
//! files of many GB, one after the other, and a hard disk seeks for each,
//! while it has nothing to do in the minute before. The pieces come
//! into the system's file cache, where the title's own reads find them; how
//! much is kept there, and for how long, stays the system's choice.
//!
//! `load-reads.txt` has the files (`f <path>`) and their pieces in the order
//! they are read (`r <file> <first block> <blocks>`).

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs::File;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_CURRENT, GetFileInformationByHandle, GetFinalPathNameByHandleW, SetFilePointerEx,
};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

/// A list is made of whole blocks.
const BLOCK: u64 = 64 << 10;
/// Blocks listed at most: 3 GB.
const MOST: usize = (3 << 30) / BLOCK as usize;
/// The blocks whose order on the disk counts over the order they were asked
/// for in (256 MB): the reads stay ahead of the title's, and seek little.
const WINDOW: usize = 4096;
/// Blocks between two pieces that cost less to read than to pass over.
const GAP: u32 = 4;
/// No reading ahead with less memory free than this.
const FREE: u64 = 3 << 30;
/// The world is still coming in for a while once the game is in play.
const AFTER: Duration = Duration::from_secs(60);

#[derive(Debug, PartialEq)]
struct Piece {
    file: u32,
    first: u32,
    blocks: u32,
}

#[derive(Default)]
struct Seen {
    /// The title's folder, as the system writes its path.
    root: PathBuf,
    /// By volume and file number: its place in `paths`, if it is the title's.
    ids: HashMap<(u32, u64), Option<u32>>,
    paths: Vec<PathBuf>,
    /// `(file, block)` in the order first asked for.
    blocks: Vec<(u32, u32)>,
    had: HashSet<(u32, u32)>,
}

static NOTING: AtomicBool = AtomicBool::new(false);
static SEEN: Mutex<Option<Seen>> = Mutex::new(None);

/// Reads ahead what the last start read of the title's files in `title_dir`,
/// and lists what this one reads, in `dir`.
pub fn start(title_dir: &Path, dir: &Path) {
    let Ok(root) = title_dir.canonicalize() else { return };
    let list = dir.join("load-reads.txt");
    *SEEN.lock().unwrap_or_else(PoisonError::into_inner) = Some(Seen { root: root.clone(), ..Seen::default() });
    NOTING.store(true, Ordering::Release);
    let spawned = std::thread::Builder::new().name("larp-load-ahead".into()).spawn(move || {
        let (paths, pieces) = parse(&std::fs::read_to_string(&list).unwrap_or_default(), &root);
        let began = Instant::now();
        let (bytes, why) = read_ahead(&paths, &pieces);
        tracing::info!(
            pieces = pieces.len(),
            mb = bytes >> 20,
            ms = began.elapsed().as_millis() as u64,
            "load ahead: the title's files as the last start read them, {why}"
        );
        while !larp_gpu::pipeline::in_play() {
            std::thread::sleep(Duration::from_secs(1));
        }
        std::thread::sleep(AFTER);
        NOTING.store(false, Ordering::Release);
        let Some(seen) = SEEN.lock().unwrap_or_else(PoisonError::into_inner).take() else { return };
        let (pieces, blocks) = (pieces_of(&seen.blocks), seen.blocks.len());
        let tmp = list.with_extension("tmp");
        let saved = std::fs::write(&tmp, text(&seen.paths, &pieces)).and_then(|()| std::fs::rename(&tmp, &list));
        match saved {
            Ok(()) => tracing::info!(pieces = pieces.len(), mb = blocks as u64 * BLOCK >> 20, "load ahead: this start's reads are listed"),
            Err(e) => tracing::warn!(error = %e, "load ahead: the list of this start's reads was not written"),
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "load ahead: no thread; nothing is read ahead");
        NOTING.store(false, Ordering::Release);
    }
}

/// `len` bytes at `at` were read from `file`; without `at`, the `len` bytes
/// before its file pointer.
pub(crate) fn note(file: HANDLE, at: Option<u64>, len: u64) {
    if len == 0 || !NOTING.load(Ordering::Acquire) {
        return;
    }
    // SAFETY: plain queries of a handle the caller has open, into locals.
    let (id, at) = unsafe {
        let mut info: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
        if GetFileInformationByHandle(file, &mut info) == 0 {
            return;
        }
        let at = at.unwrap_or_else(|| {
            let mut now = 0;
            SetFilePointerEx(file, 0, &mut now, FILE_CURRENT);
            (now as u64).saturating_sub(len)
        });
        ((info.dwVolumeSerialNumber, u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow)), at)
    };
    let mut seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(Seen { root, ids, paths, blocks, had }) = &mut *seen else { return };
    let place = *ids.entry(id).or_insert_with(|| {
        let path = path_of(file).filter(|p| p.starts_with(&*root))?;
        paths.push(path);
        Some(paths.len() as u32 - 1)
    });
    let Some(place) = place else { return };
    for block in at / BLOCK..(at + len).div_ceil(BLOCK) {
        let block = (place, block as u32);
        if blocks.len() < MOST && had.insert(block) {
            blocks.push(block);
        }
    }
}

fn path_of(file: HANDLE) -> Option<PathBuf> {
    let mut name = [0u16; 1024];
    // SAFETY: writes at most the buffer's length.
    let len = unsafe { GetFinalPathNameByHandleW(file, name.as_mut_ptr(), name.len() as u32, 0) } as usize;
    (len > 0 && len < name.len()).then(|| std::ffi::OsString::from_wide(&name[..len]).into())
}

fn pieces_of(blocks: &[(u32, u32)]) -> Vec<Piece> {
    let mut pieces: Vec<Piece> = Vec::new();
    for window in blocks.chunks(WINDOW) {
        let mut window = window.to_vec();
        window.sort_unstable();
        let from = pieces.len();
        for (file, block) in window {
            match pieces[from..].last_mut() {
                Some(p) if p.file == file && block <= p.first + p.blocks + GAP => p.blocks = block + 1 - p.first,
                _ => pieces.push(Piece { file, first: block, blocks: 1 }),
            }
        }
    }
    pieces
}

fn text(paths: &[PathBuf], pieces: &[Piece]) -> String {
    let mut text = String::new();
    for path in paths {
        let _ = writeln!(text, "f {}", path.display());
    }
    for p in pieces {
        let _ = writeln!(text, "r {} {} {}", p.file, p.first, p.blocks);
    }
    text
}

/// The list in `text`, of files under `root` alone; a line that is not one is passed over.
fn parse(text: &str, root: &Path) -> (Vec<PathBuf>, Vec<Piece>) {
    let (mut paths, mut pieces) = (Vec::new(), Vec::new());
    for line in text.lines() {
        if let Some(path) = line.strip_prefix("f ") {
            paths.push(PathBuf::from(path));
        } else if let Some(piece) = line.strip_prefix("r ") {
            let mut numbers = piece.split(' ').map(str::parse);
            if let (Some(Ok(file)), Some(Ok(first)), Some(Ok(blocks))) = (numbers.next(), numbers.next(), numbers.next()) {
                pieces.push(Piece { file, first, blocks });
            }
        }
    }
    pieces.retain(|p| paths.get(p.file as usize).is_some_and(|path| path.starts_with(root)));
    (paths, pieces)
}

/// Returns the bytes read and why it ended.
fn read_ahead(paths: &[PathBuf], pieces: &[Piece]) -> (u64, &'static str) {
    let mut files: Vec<Option<File>> = paths.iter().map(|_| None).collect();
    let mut scratch = vec![0; 1 << 20];
    let mut bytes = 0;
    for p in pieces {
        let file = &mut files[p.file as usize];
        if file.is_none() {
            *file = File::open(&paths[p.file as usize]).ok();
        }
        let Some(file) = file else { continue };
        let mut at = u64::from(p.first) * BLOCK;
        let end = at + u64::from(p.blocks) * BLOCK;
        while at < end {
            if larp_gpu::pipeline::in_play() {
                return (bytes, "as far as it came before play");
            }
            if free_memory() < FREE {
                return (bytes, "as far as memory was free");
            }
            let len = scratch.len().min((end - at) as usize);
            match file.seek_read(&mut scratch[..len], at) {
                Ok(n) if n > 0 => {
                    at += n as u64;
                    bytes += n as u64;
                }
                _ => break,
            }
        }
    }
    (bytes, "all of them")
}

fn free_memory() -> u64 {
    // SAFETY: plain query into a sized local.
    unsafe {
        let mut memory: MEMORYSTATUSEX = std::mem::zeroed();
        memory.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        GlobalMemoryStatusEx(&mut memory);
        memory.ullAvailPhys
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_is_in_disk_order_within_a_window_and_reads_back() {
        let piece = |file, first, blocks| Piece { file, first, blocks };
        // A gap of 4 blocks is read over, one of 5 is not; another file is its own piece.
        let pieces = pieces_of(&[(0, 30), (1, 5), (0, 10), (0, 11), (0, 16), (0, 22)]);
        assert_eq!(pieces, [piece(0, 10, 7), piece(0, 22, 1), piece(0, 30, 1), piece(1, 5, 1)]);
        // Blocks of the next window come after, wherever they lie.
        let mut blocks: Vec<_> = (0..WINDOW as u32).map(|b| (0, 100 + b)).collect();
        blocks.push((0, 1));
        assert_eq!(pieces_of(&blocks), [piece(0, 100, WINDOW as u32), piece(0, 1, 1)]);

        let root = Path::new(r"\\?\G:\title");
        let paths = [root.join("a b.bin"), PathBuf::from(r"\\?\G:\other\c.bin")];
        let (read, kept) = parse(&(text(&paths, &pieces) + "r 9 0 1\nr 0 x 1\nnonsense"), root);
        assert_eq!(read, paths);
        assert_eq!(kept, pieces[..3], "not a file elsewhere, nor one not listed");
    }

    #[test]
    fn notes_reads_by_place_and_by_file_pointer() {
        use std::io::{Read, Seek, SeekFrom};
        use std::os::windows::io::AsRawHandle;
        let dir = std::env::temp_dir().join(format!("larp-load-ahead-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.bin"), vec![7; 5 * BLOCK as usize]).unwrap();
        *SEEN.lock().unwrap() = Some(Seen { root: dir.canonicalize().unwrap(), ..Seen::default() });
        NOTING.store(true, Ordering::Release);
        let mut file = File::open(dir.join("a.bin")).unwrap();
        note(file.as_raw_handle(), Some(3 * BLOCK - 1), 2);
        file.seek(SeekFrom::Start(4 * BLOCK)).unwrap();
        file.read_exact(&mut [0; 100]).unwrap();
        note(file.as_raw_handle(), None, 100);
        note(file.as_raw_handle(), Some(2 * BLOCK), 1);
        NOTING.store(false, Ordering::Release);
        let seen = SEEN.lock().unwrap().take().unwrap();
        assert_eq!(seen.blocks, [(0, 2), (0, 3), (0, 4)]);
        let (bytes, why) = read_ahead(&seen.paths, &pieces_of(&seen.blocks));
        assert!(bytes == 3 * BLOCK || why == "as far as memory was free");
        drop(file);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
