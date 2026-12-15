//! What every thread does while a frame takes long: with `LARP_FREEZE_LOG=1`,
//! `freezes.log` in `LARP_DATA_DIR` gets a sample of all threads from
//! [`FREEZE`] into a frame on, and one every [`NORMAL_EVERY`] at any point of a
//! frame, to compare with.
//!
//! The lines, by their first word:
//! - `T <thread> <start> <name>`: a thread, when first seen and when the number has another thread or name.
//! - `S <number> <place> <place> ...`: a stack, innermost first, when first seen.
//! - `freeze` or `normal`, then `at=<ms since 1970> frame= ms=<into the frame>
//!   took_us=<the sample> other_running=<threads of other programs> free_mb=`,
//!   then `<thread>:<state>.<wait reason>:<processor ms so far>:<stack>` for each
//!   thread (the kernel's `KTHREAD_STATE` and `KWAIT_REASON` when the sample began; a stack of 0 was not
//!   read), the highest priority first. The frame's end ends the sample: the threads left are not in it.
//! - `end frame= ms=`: a frame that had `freeze` samples is over.
//!
//! A thread is suspended only while its registers and stack are copied, by
//! system calls and one `memcpy` into memory allocated before: it may hold any
//! lock, the unwinder's and the heap's too. The copy is walked after it runs again.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::Write as _;
use std::time::{Duration, Instant, SystemTime};

use windows_sys::Wdk::System::SystemInformation::{NtQuerySystemInformation, SystemProcessInformation};
use windows_sys::Wdk::System::Threading::{NtQueryInformationThread, ThreadBasicInformation};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Diagnostics::Debug::{
    CONTEXT, CONTEXT_FULL_AMD64, GetThreadContext, RtlLookupFunctionEntry,
};
use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_READWRITE, VirtualQuery};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessId, GetCurrentThread, GetCurrentThreadId, OpenThread, ResumeThread, SetThreadPriority,
    SuspendThread, THREAD_GET_CONTEXT, THREAD_PRIORITY_HIGHEST, THREAD_PRIORITY_TIME_CRITICAL,
    THREAD_QUERY_INFORMATION, THREAD_SUSPEND_RESUME,
};
use windows_sys::Win32::System::WindowsProgramming::{SYSTEM_PROCESS_INFORMATION, SYSTEM_THREAD_INFORMATION};

use crate::crash::{MAX_FRAMES, gpr, locate};
use crate::stacks::{BasicInfo, name_of, start_of};

/// How long a frame runs before it is sampled: twice a usual one.
const FREEZE: Duration = Duration::from_millis(200);
/// Between the samples of one frame, and the most of them.
const FREEZE_EVERY: Duration = Duration::from_millis(100);
const FREEZE_MOST: u32 = 40;
const NORMAL_EVERY: Duration = Duration::from_secs(2);
/// The file takes no more after this.
const MOST_BYTES: u64 = 200 << 20;
/// Of each stack, from its innermost end.
const COPIED: usize = 64 << 10;

/// Starts the recorder if `LARP_FREEZE_LOG=1`; `frame` is the number of the
/// title's frame now.
pub fn record_freezes(frame: fn() -> u64) {
    if !std::env::var("LARP_FREEZE_LOG").is_ok_and(|v| v.trim() == "1") {
        return;
    }
    let Some(dir) = std::env::var_os("LARP_DATA_DIR") else {
        tracing::warn!("freezes: LARP_FREEZE_LOG needs LARP_DATA_DIR; nothing is recorded");
        return;
    };
    let path = std::path::Path::new(&dir).join("freezes.log");
    let file = match std::fs::File::create(&path) {
        Ok(file) => file,
        Err(e) => {
            tracing::warn!(error = %e, path = %path.display(), "freezes: no file; nothing is recorded");
            return;
        }
    };
    let spawned = std::thread::Builder::new().name("larp-freezes".into()).spawn(move || watch(frame, file));
    match spawned {
        Ok(_) => tracing::info!(path = %path.display(), "freezes: every thread is sampled in long frames (LARP_FREEZE_LOG)"),
        Err(e) => tracing::warn!(error = %e, "freezes: no thread; nothing is recorded"),
    }
}

fn watch(frame: fn() -> u64, mut file: std::fs::File) {
    // The title's threads run above normal: at normal this one gets no turn in a
    // frame in which they keep every processor. It sleeps nearly all the time.
    // SAFETY: this thread's own priority.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
    let mut sampler = Sampler::default();
    let (mut now_in, mut since, mut taken) = (frame(), Instant::now(), 0);
    let mut last = Instant::now();
    let mut written = 0;
    while written < MOST_BYTES {
        // A frame that ended in a sample is noted at once.
        if frame() == now_in {
            std::thread::sleep(Duration::from_millis(20));
        }
        let mut out = String::new();
        let current = frame();
        if current != now_in {
            if taken > 0 {
                let _ = writeln!(out, "end frame={now_in} ms={}", since.elapsed().as_millis());
            }
            (now_in, since, taken) = (current, Instant::now(), 0);
        }
        let into = since.elapsed();
        let kind = if taken < FREEZE_MOST && into >= FREEZE && (taken == 0 || last.elapsed() >= FREEZE_EVERY) {
            taken += 1;
            Some("freeze")
        } else if into < FREEZE && last.elapsed() >= NORMAL_EVERY {
            Some("normal")
        } else {
            None
        };
        if let Some(kind) = kind {
            sampler.sample(kind, frame, current, into, &mut out);
            last = Instant::now();
        }
        if !out.is_empty() {
            written += out.len() as u64;
            if file.write_all(out.as_bytes()).is_err() {
                return;
            }
        }
    }
}

struct Sampler {
    /// The system's list of processes, as 8-byte words for its alignment.
    list: Vec<u64>,
    copy: Copy,
    /// By thread number: when the thread was made, and its name.
    names: HashMap<u32, (i64, String)>,
    stacks: HashMap<Vec<u64>, usize>,
}

impl Default for Sampler {
    fn default() -> Self {
        Self {
            list: vec![0; 64 << 10],
            copy: Copy { from: 0, len: 0, words: vec![0; COPIED / 8] },
            names: Default::default(),
            stacks: HashMap::new(),
        }
    }
}

impl Sampler {
    fn sample(&mut self, kind: &str, frame: fn() -> u64, now_in: u64, into: Duration, out: &mut String) {
        let began = Instant::now();
        let at = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        // SAFETY: plain queries.
        let (me, process) = unsafe { (GetCurrentThreadId(), GetCurrentProcessId()) };
        let Some((mut threads, others)) = threads(&mut self.list, process) else { return };
        // A thread's registers are had once it gets a processor: one that starves
        // must not keep the others waiting.
        threads.sort_by_key(|t| std::cmp::Reverse(t.Priority));
        let mut line = String::new();
        for t in threads {
            let id = t.ClientId.UniqueThread as usize as u32;
            if id == me {
                continue;
            }
            if frame() != now_in {
                break;
            }
            // SAFETY: opens a thread by its id.
            let thread = unsafe {
                OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION, 0, id)
            };
            if thread.is_null() {
                continue;
            }
            let named = (t.Reserved1[2], name_of(thread));
            if self.names.get(&id) != Some(&named) {
                let _ = writeln!(out, "T {id} {} {}", locate(start_of(thread)), named.1);
                self.names.insert(id, named);
            }
            let frames = self.copy.take(thread).map(|context| self.copy.walk(context)).unwrap_or_default();
            // SAFETY: we opened it.
            unsafe { CloseHandle(thread) };
            let stack = if frames.is_empty() {
                0
            } else {
                let next = self.stacks.len() + 1;
                *self.stacks.entry(frames).or_insert_with_key(|frames| {
                    let _ = write!(out, "S {next}");
                    for pc in frames {
                        let _ = write!(out, " {}", locate(*pc as usize));
                    }
                    out.push('\n');
                    next
                })
            };
            let cpu_ms = (t.Reserved1[0] + t.Reserved1[1]) / 10_000;
            let _ = write!(line, " {id}:{}.{}:{cpu_ms}:{stack}", t.ThreadState, t.WaitReason);
        }
        let _ = writeln!(
            out,
            "{kind} at={at} frame={now_in} ms={} took_us={} other_running={others} free_mb={}{line}",
            into.as_millis(),
            began.elapsed().as_micros(),
            free_mb()
        );
    }
}

fn free_mb() -> u64 {
    // SAFETY: zeroed is valid; its size is set before use.
    let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    status.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: writes `status`.
    unsafe { GlobalMemoryStatusEx(&mut status) };
    status.ullAvailPhys >> 20
}

/// The threads of `process` as the system lists them now, and how many of other
/// processes run on a processor. `None` if the list cannot be had.
fn threads(list: &mut Vec<u64>, process: u32) -> Option<(Vec<SYSTEM_THREAD_INFORMATION>, usize)> {
    const TOO_SHORT: i32 = 0xC000_0004_u32 as i32;
    const RUNNING: u32 = 2;
    loop {
        let mut needed = 0;
        // SAFETY: writes at most the buffer's length.
        let status = unsafe {
            NtQuerySystemInformation(
                SystemProcessInformation,
                list.as_mut_ptr().cast(),
                size_of_val(list.as_slice()) as u32,
                &mut needed,
            )
        };
        match status {
            0 => break,
            // More threads can start before the next try.
            TOO_SHORT => list.resize(needed as usize / 8 + (8 << 10), 0),
            _ => return None,
        }
    }
    let (mut ours, mut others) = (Vec::new(), 0);
    let mut entry: *const u8 = list.as_ptr().cast();
    loop {
        // SAFETY: the system's entries follow each other in the buffer, each
        // process with its threads behind it, 8-byte aligned.
        let (p, threads) = unsafe {
            let p = &*entry.cast::<SYSTEM_PROCESS_INFORMATION>();
            let first = entry.add(size_of::<SYSTEM_PROCESS_INFORMATION>()).cast::<SYSTEM_THREAD_INFORMATION>();
            (p, std::slice::from_raw_parts(first, p.NumberOfThreads as usize))
        };
        match p.UniqueProcessId as usize as u32 {
            id if id == process => ours = threads.to_vec(),
            // The idle process runs where nothing else does.
            0 => {}
            _ => others += threads.iter().filter(|t| t.ThreadState == RUNNING).count(),
        }
        if p.NextEntryOffset == 0 {
            return Some((ours, others));
        }
        // SAFETY: the next entry, in the same buffer.
        entry = unsafe { entry.add(p.NextEntryOffset as usize) };
    }
}

/// `GetThreadContext` wants a 16-byte aligned context.
#[repr(C, align(16))]
struct Aligned(CONTEXT);

/// The innermost part of a thread's stack, copied.
struct Copy {
    /// The address `words` were copied from, and how many of them.
    from: u64,
    len: usize,
    words: Vec<u64>,
}

impl Copy {
    /// Copies `thread`'s registers and stack; `None` if it ended or is not to be read.
    fn take(&mut self, thread: HANDLE) -> Option<Aligned> {
        // SAFETY: zeroed is a valid CONTEXT.
        let mut context = Aligned(unsafe { std::mem::zeroed() });
        context.0.ContextFlags = CONTEXT_FULL_AMD64;
        (self.from, self.len) = (0, 0);
        // SAFETY: a thread that is not this one. Until it is resumed this thread
        // only makes system calls and copies memory: no lock, no allocation.
        unsafe {
            // On a busy processor this thread could wait for its turn with the
            // other one stopped: a freeze of its own. So it goes first for this moment.
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
            if SuspendThread(thread) == u32::MAX {
                SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
                return None;
            }
            // Also waits until the thread has stopped.
            let known = GetThreadContext(thread, &mut context.0) != 0;
            if known && let Some(end) = stack_end(thread, context.0.Rsp) {
                self.from = context.0.Rsp & !7;
                self.len = (((end - self.from) / 8) as usize).min(self.words.len());
                std::ptr::copy_nonoverlapping(self.from as *const u64, self.words.as_mut_ptr(), self.len);
            }
            ResumeThread(thread);
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
            known.then_some(context)
        }
    }

    fn word(&self, address: u64) -> Option<u64> {
        let offset = address.checked_sub(self.from)?;
        (offset % 8 == 0).then(|| self.words[..self.len].get((offset / 8) as usize).copied())?
    }

    /// The program counters from `context` outwards. Reads the stack only in the
    /// copy: a wrong turn ends the walk, where `RtlVirtualUnwind` would fault.
    fn walk(&self, context: Aligned) -> Vec<u64> {
        let mut context = context.0;
        let mut frames = vec![context.Rip];
        while frames.len() < MAX_FRAMES {
            let before = context.Rsp;
            if self.step(&mut context).is_none() || context.Rip == 0 || context.Rsp <= before {
                break;
            }
            frames.push(context.Rip);
        }
        frames
    }

    /// Undoes the innermost call of `context` (the x64 unwind codes). A program
    /// counter in an epilogue is taken for one in the body: that frame's caller
    /// can come out wrong.
    fn step(&self, context: &mut CONTEXT) -> Option<()> {
        const CHAINED: u8 = 4;
        let mut image = 0;
        // SAFETY: looks up the function table entry covering `Rip`, if any.
        let mut entry = unsafe { RtlLookupFunctionEntry(context.Rip, &mut image, std::ptr::null_mut()) };
        let mut chained = false;
        while !entry.is_null() {
            // SAFETY: the entry and its unwind information are the module's, loaded with it.
            let (begin, info) = unsafe {
                (u64::from((*entry).BeginAddress), (image + u64::from((*entry).Anonymous.UnwindData)) as *const u8)
            };
            // SAFETY: as above: a head of 4 bytes, then the codes.
            let (head, codes) = unsafe {
                let head = info.cast::<[u8; 4]>().read_unaligned();
                let codes = std::slice::from_raw_parts(info.add(4).cast::<[u8; 2]>(), head[2] as usize);
                (head, codes)
            };
            let wide = |i: usize| codes.get(i).map(|&c| u64::from(u16::from_le_bytes(c)));
            let far = |i: usize| Some(wide(i)? | wide(i + 1)? << 16);
            // How much of the prologue has run.
            let ran = if chained { u64::MAX } else { context.Rip - image - begin };
            let frame = (head[3] & 15, u64::from(head[3] >> 4) * 16);
            let set = codes.iter().any(|&[at, op]| op & 15 == 3 && u64::from(at) <= ran);
            let base = if frame.0 != 0 && (set || chained) { *gpr(context, frame.0) - frame.1 } else { context.Rsp };
            let mut i = 0;
            while let Some(&[at, op]) = codes.get(i) {
                let (op, arg) = (op & 15, op >> 4);
                let done = u64::from(at) <= ran;
                let slots = match op {
                    0 | 2 | 3 | 10 => 1,
                    1 if arg == 0 => 2,
                    1 => 3,
                    4 | 6 | 8 => 2,
                    5 | 7 | 9 => 3,
                    _ => return None,
                };
                if done {
                    match op {
                        0 => {
                            *gpr(context, arg) = self.word(context.Rsp)?;
                            context.Rsp += 8;
                        }
                        1 if arg == 0 => context.Rsp += wide(i + 1)? * 8,
                        1 => context.Rsp += far(i + 1)?,
                        2 => context.Rsp += u64::from(arg) * 8 + 8,
                        3 => context.Rsp = base,
                        4 => *gpr(context, arg) = self.word(base + wide(i + 1)? * 8)?,
                        5 => *gpr(context, arg) = self.word(base + far(i + 1)?)?,
                        10 => {
                            let at = context.Rsp + u64::from(arg) * 8;
                            (context.Rip, context.Rsp) = (self.word(at)?, self.word(at + 24)?);
                            return Some(());
                        }
                        // Epilogues, and the XMM registers, which no address depends on.
                        _ => {}
                    }
                }
                i += slots;
            }
            if head[0] >> 3 & CHAINED == 0 {
                break;
            }
            // Behind the codes, an even number of them.
            // SAFETY: the entry this one continues, as above.
            entry = unsafe { info.add(4 + (codes.len() + 1 & !1) * 2).cast_mut().cast() };
            chained = true;
        }
        context.Rip = self.word(context.Rsp)?;
        context.Rsp += 8;
        Some(())
    }
}

/// The end of the stack `rsp` is in: the thread's, or the memory a title
/// switched the thread to.
///
/// # Safety
/// `thread` is suspended. Makes system calls only.
unsafe fn stack_end(thread: HANDLE, rsp: u64) -> Option<u64> {
    // SAFETY: zeroed is valid for both; the calls write them. A suspended
    // thread's TEB is there: its NT_TIB holds the stack base at +8 and the
    // stack limit at +0x10.
    unsafe {
        let mut info: BasicInfo = std::mem::zeroed();
        let status = NtQueryInformationThread(
            thread,
            ThreadBasicInformation,
            (&raw mut info).cast(),
            size_of::<BasicInfo>() as u32,
            std::ptr::null_mut(),
        );
        if status == 0 && !info.teb.is_null() {
            let (high, low) = (info.teb.add(1).read() as u64, info.teb.add(2).read() as u64);
            if (low..high).contains(&rsp) {
                return Some(high);
            }
        }
        let mut memory: MEMORY_BASIC_INFORMATION = std::mem::zeroed();
        let known = VirtualQuery(rsp as *const _, &mut memory, size_of_val(&memory)) != 0;
        (known && memory.State == MEM_COMMIT && memory.Protect == PAGE_READWRITE)
            .then(|| memory.BaseAddress as u64 + memory.RegionSize as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[inline(never)]
    fn parked(depth: u32, ready: &mpsc::Sender<()>, wait: &mpsc::Receiver<()>) -> u32 {
        let kept = std::hint::black_box([depth; 64]);
        if depth == 0 {
            ready.send(()).unwrap();
            let _ = wait.recv();
        } else {
            parked(depth - 1, ready, wait);
        }
        std::hint::black_box(kept)[depth as usize]
    }

    #[test]
    fn a_waiting_threads_stack_is_walked_to_its_start() {
        let (ready, is_ready) = mpsc::channel();
        let (done, wait) = mpsc::channel();
        let thread = std::thread::spawn(move || parked(5, &ready, &wait));
        is_ready.recv().unwrap();
        use std::os::windows::io::AsRawHandle;
        let mut copy = Sampler::default().copy;
        // The channel's wait begins a moment after `send`: the stack is complete at any point of it.
        let context = copy.take(thread.as_raw_handle().cast()).unwrap();
        let frames = copy.walk(context);
        done.send(()).unwrap();
        thread.join().unwrap();
        let (entry, mut image) = (parked as *const () as u64, 0);
        let function = |pc| {
            // SAFETY: a lookup in this program's function table.
            let e = unsafe { RtlLookupFunctionEntry(pc, &mut image, std::ptr::null_mut()) };
            // SAFETY: the table's entry.
            (!e.is_null()).then(|| image + u64::from(unsafe { (*e).BeginAddress }))
        };
        let functions: Vec<_> = frames.iter().copied().map(function).collect();
        assert_eq!(functions.iter().filter(|f| **f == Some(entry)).count(), 6, "{functions:x?}");
        // Past them to the system's thread start: the walk did not end on the way.
        let last = locate(*frames.last().unwrap() as usize).to_lowercase();
        assert!(last.starts_with("ntdll.dll"), "{last}");
    }

    #[test]
    fn a_sample_lists_the_threads_with_their_stacks() {
        let (done, wait) = mpsc::channel::<()>();
        let thread = std::thread::Builder::new()
            .name("a sampled thread".into())
            .spawn(move || {
                let _ = wait.recv();
            })
            .unwrap();
        let (mut sampler, mut out) = (Sampler::default(), String::new());
        sampler.sample("normal", || 7, 7, Duration::from_millis(30), &mut out);
        sampler.sample("freeze", || 8, 8, Duration::from_millis(200), &mut out);
        done.send(()).unwrap();
        thread.join().unwrap();
        let named: Vec<_> = out.lines().filter(|l| l.ends_with("a sampled thread")).collect();
        assert_eq!(named.len(), 1, "{out}");
        let id = named[0].split(' ').nth(1).unwrap();
        for kind in ["normal at=", "freeze at="] {
            let line = out.lines().find(|l| l.starts_with(kind)).unwrap();
            let entry = line.split(' ').find(|w| w.starts_with(&format!("{id}:"))).unwrap();
            let stack = entry.rsplit(':').next().unwrap();
            assert!(out.lines().any(|l| l.starts_with(&format!("S {stack} "))), "{entry}");
        }
        // A frame that is over has no threads to show.
        let mut out = String::new();
        sampler.sample("freeze", || 9, 8, Duration::from_millis(300), &mut out);
        assert!(out.starts_with("freeze at=") && !out.contains(&format!(" {id}:")), "{out}");
    }
}
