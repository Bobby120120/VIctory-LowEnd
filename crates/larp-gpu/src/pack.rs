//! One file with the small cache files a start reads (shader translations and
//! pipeline blobs), so that a start reads them in one sweep: on a hard disk
//! some 8,000 files opened one by one took 95 s, most of it seeking.
//!
//! `load-pack.bin` is a list of records: the blake3 hash of the file's path,
//! the length (u32, little-endian), the first 16 bytes of the content's blake3
//! hash, the content. The last record of a path counts. The files stay what the
//! caches are made of: one that is not in the pack is read from its file and added, and the
//! pack can be deleted. It is read once at the start, into the system's file
//! cache, and let go when the game is in play, where nothing is added.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::os::windows::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

type Key = [u8; 32];
const HEAD: usize = 32 + 4 + 16;
/// No cache file is near this long: a longer one is a damaged record.
const LONGEST: usize = 256 << 20;
/// Nothing is added past this. A start asks for nearly 1 GB, more with each new place.
const MOST: u64 = 1 << 30;

struct Entry {
    at: u64,
    len: u32,
    asked: bool,
}

#[derive(Default)]
struct Index {
    entries: HashMap<Key, Entry>,
    /// The file is read to its end.
    whole: bool,
}

struct Pack {
    path: PathBuf,
    file: File,
    index: Mutex<Index>,
    more: Condvar,
}

struct Added {
    key: Key,
    bytes: Vec<u8>,
    replace: bool,
}

static PACK: OnceLock<Pack> = OnceLock::new();
static ADD: Mutex<Option<Sender<Added>>> = Mutex::new(None);

/// Uses the pack in `dir` (the `pipelines` folder of the cache) for this
/// start; an empty one if the files it was made from were deleted.
pub fn open(dir: &Path) {
    let has_files = |dir: PathBuf| std::fs::read_dir(dir).is_ok_and(|mut files| files.next().is_some());
    let kept = has_files(dir.join("blobs")) && has_files(dir.with_file_name("shaders"));
    let opened = Pack::open(&dir.join("load-pack.bin")).and_then(|pack| {
        if !kept {
            pack.file.set_len(0)?;
        }
        Ok(pack)
    });
    let pack = match opened {
        Ok(pack) => pack,
        Err(e) => {
            tracing::warn!(error = %e, dir = %dir.display(), "load pack: not opened; the cache files are read one by one");
            return;
        }
    };
    if PACK.set(pack).is_err() {
        return;
    }
    let (send, added) = channel();
    *ADD.lock().unwrap_or_else(PoisonError::into_inner) = Some(send);
    let spawned = std::thread::Builder::new().name("larp-load-pack".into()).spawn(move || {
        let Some(pack) = PACK.get() else { return };
        let began = Instant::now();
        let mut end = pack.read_all();
        tracing::info!(files = pack.index().entries.len(), mb = end >> 20, ms = began.elapsed().as_millis() as u64, "load pack: read");
        let (mut files, from) = (0u64, end);
        while !crate::pipeline::in_play() {
            match added.recv_timeout(Duration::from_secs(1)) {
                Ok(add) => match pack.add(&mut end, &add) {
                    Ok(added) => files += u64::from(added),
                    Err(e) => {
                        tracing::warn!(error = %e, "load pack: not written; nothing more is added");
                        break;
                    }
                },
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        *ADD.lock().unwrap_or_else(PoisonError::into_inner) = None;
        let (asked, bytes) = pack.close(end);
        tracing::info!(asked, asked_mb = bytes >> 20, added = files, added_mb = (end - from) >> 20, "load pack: the game is in play, let go");
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "load pack: no thread; the cache files are read one by one");
        *ADD.lock().unwrap_or_else(PoisonError::into_inner) = None;
        if let Some(pack) = PACK.get() {
            pack.finish();
        }
    }
}

/// The content of the cache file at `path`, if the pack has it.
pub(crate) fn get(path: &Path) -> Option<Vec<u8>> {
    PACK.get()?.get(&key(path))
}

/// Puts the content of the cache file at `path` in the pack, over what it has
/// of that file only if `replace`.
pub(crate) fn add(path: &Path, bytes: &[u8], replace: bool) {
    if let Some(send) = &*ADD.lock().unwrap_or_else(PoisonError::into_inner) {
        let _ = send.send(Added { key: key(path), bytes: bytes.to_vec(), replace });
    }
}

fn key(path: &Path) -> Key {
    *blake3::hash(path.as_os_str().as_encoded_bytes()).as_bytes()
}

fn check(bytes: &[u8]) -> [u8; 16] {
    let mut check = [0; 16];
    check.copy_from_slice(&blake3::hash(bytes).as_bytes()[..16]);
    check
}

impl Pack {
    fn open(path: &Path) -> std::io::Result<Pack> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let file = File::options().read(true).write(true).create(true).truncate(false).open(path)?;
        Ok(Pack { path: path.to_owned(), file, index: Mutex::default(), more: Condvar::new() })
    }

    fn index(&self) -> MutexGuard<'_, Index> {
        self.index.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reads the file once, front to back; returns where its whole records
    /// end. What follows them (a record cut off by the end of a run) is
    /// written over.
    fn read_all(&self) -> u64 {
        let mut end = 0;
        // A handle of its own: `get` moves the file pointer of `file` meanwhile.
        let file = match File::open(&self.path) {
            Ok(file) => file,
            Err(e) => {
                tracing::warn!(error = %e, "load pack: not read");
                let _ = self.file.set_len(0);
                self.finish();
                return 0;
            }
        };
        let mut from = BufReader::with_capacity(1 << 20, file);
        let mut bytes = Vec::new();
        let mut head = [0; HEAD];
        while from.read_exact(&mut head).is_ok() {
            let mut key = [0; 32];
            key.copy_from_slice(&head[..32]);
            let len = u32::from_le_bytes([head[32], head[33], head[34], head[35]]);
            if len == 0 || len as usize > LONGEST {
                break;
            }
            bytes.resize(len as usize, 0);
            if from.read_exact(&mut bytes).is_err() {
                break;
            }
            self.index().entries.insert(key, Entry { at: end, len, asked: false });
            self.more.notify_all();
            end += (HEAD + len as usize) as u64;
        }
        self.finish();
        end
    }

    /// No more entries come from the file: nobody waits for one.
    fn finish(&self) {
        self.index().whole = true;
        self.more.notify_all();
    }

    fn get(&self, key: &Key) -> Option<Vec<u8>> {
        let (at, len) = {
            let mut index = self.index();
            loop {
                if let Some(entry) = index.entries.get_mut(key) {
                    entry.asked = true;
                    break (entry.at, entry.len);
                }
                if index.whole {
                    return None;
                }
                index = self.more.wait(index).unwrap_or_else(PoisonError::into_inner);
            }
        };
        let mut record = vec![0; HEAD + len as usize];
        let mut done = 0;
        while done < record.len() {
            match self.file.seek_read(&mut record[done..], at + done as u64) {
                Ok(n) if n > 0 => done += n,
                _ => break,
            }
        }
        let bytes = record.split_off(HEAD);
        if record[..32] == key[..] && record[36..] == check(&bytes) {
            return Some(bytes);
        }
        // Damaged: the caller reads the file, and adds it again.
        self.index().entries.remove(key);
        None
    }

    /// Writes a record at `end`, unless the pack has the file already.
    fn add(&self, end: &mut u64, add: &Added) -> std::io::Result<bool> {
        let known = self.index().entries.contains_key(&add.key);
        if add.bytes.is_empty() || add.bytes.len() > LONGEST || (known && !add.replace) {
            return Ok(false);
        }
        if *end + (HEAD + add.bytes.len()) as u64 > MOST {
            return Ok(false);
        }
        let len = add.bytes.len() as u32;
        let record = [&add.key[..], &len.to_le_bytes(), &check(&add.bytes), &add.bytes].concat();
        let mut done = 0;
        while done < record.len() {
            done += self.file.seek_write(&record[done..], *end + done as u64)?;
        }
        self.index().entries.insert(add.key, Entry { at: *end, len, asked: true });
        *end += record.len() as u64;
        Ok(true)
    }

    /// Nothing is had from the pack after this. Returns how many files were
    /// asked for and their bytes; a pack mostly of others is started anew.
    fn close(&self, end: u64) -> (usize, u64) {
        let entries = std::mem::take(&mut self.index().entries);
        let asked = entries.values().filter(|e| e.asked);
        let (files, bytes) = asked.fold((0, 0), |(n, b), e| (n + 1, b + u64::from(e.len)));
        let _ = self.file.set_len(if bytes < end / 2 { 0 } else { end });
        (files, bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn added(key: u8, bytes: &[u8], replace: bool) -> Added {
        Added { key: [key; 32], bytes: bytes.to_vec(), replace }
    }

    #[test]
    fn gives_back_what_was_added_and_drops_a_record_cut_off() {
        let path = std::env::temp_dir().join(format!("larp-load-pack-{}.bin", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let pack = Pack::open(&path).unwrap();
        let mut end = pack.read_all();
        assert_eq!((end, pack.get(&[1; 32])), (0, None));
        assert!(pack.add(&mut end, &added(1, b"one", false)).unwrap());
        assert!(pack.add(&mut end, &added(2, b"two", false)).unwrap());
        assert!(!pack.add(&mut end, &added(1, b"other", false)).unwrap(), "the pack has it");
        assert!(pack.add(&mut end, &added(1, b"newer", true)).unwrap());
        let whole = end;
        assert!(pack.add(&mut end, &added(3, b"cut off", false)).unwrap());
        pack.file.set_len(end - 1).unwrap();
        drop(pack);

        let pack = Pack::open(&path).unwrap();
        assert_eq!(pack.read_all(), whole);
        assert_eq!(pack.get(&[1; 32]).as_deref(), Some(&b"newer"[..]));
        assert_eq!(pack.get(&[2; 32]).as_deref(), Some(&b"two"[..]));
        assert_eq!(pack.get(&[3; 32]), None);

        // A changed byte is seen, and the file can be added again.
        let two = (HEAD + 3 + HEAD) as u64;
        pack.file.seek_write(b"T", two).unwrap();
        assert_eq!(pack.get(&[2; 32]), None);
        let mut end = whole;
        assert!(pack.add(&mut end, &added(2, b"two", false)).unwrap());
        assert_eq!(pack.get(&[2; 32]).as_deref(), Some(&b"two"[..]));
        assert_eq!(pack.close(end), (2, 8));
        assert_eq!(pack.get(&[2; 32]), None, "closed");
        drop(pack);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_file_asked_for_while_the_pack_is_read_loses_no_other() {
        let path = std::env::temp_dir().join(format!("larp-load-pack-busy-{}.bin", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let content = |key: u8| vec![key; 300 << 10];
        let pack = Pack::open(&path).unwrap();
        let mut end = 0;
        for key in 0..60 {
            assert!(pack.add(&mut end, &added(key, &content(key), false)).unwrap());
        }
        drop(pack);

        let pack = Pack::open(&path).unwrap();
        std::thread::scope(|scope| {
            for _ in 0..3 {
                scope.spawn(|| {
                    for key in 0..60 {
                        assert_eq!(pack.get(&[key; 32]), Some(content(key)));
                    }
                });
            }
            assert_eq!(pack.read_all(), end);
        });
        assert_eq!(pack.index().entries.len(), 60);
        drop(pack);
        std::fs::remove_file(&path).unwrap();
    }
}
