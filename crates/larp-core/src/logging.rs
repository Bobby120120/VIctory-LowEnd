//! One tracing setup for every binary.
//!
//! Filter with `LARP_LOG` (falls back to `RUST_LOG`), e.g.
//! `LARP_LOG=larp_loader=trace,info`. A plain release build logs info
//! and above whatever the filter asks for; a build with the `diagnostics`
//! feature can log every level and by default logs the layer's own debug
//! lines too.
//!
//! # Levels
//!
//! - `error`: something failed and has consequences the layer cannot
//!   cover (the device is removed, a call with no fallback fails).
//! - `warn`: something went wrong or is not supported and the layer fell
//!   back in a way that may show (a feature refused, a file missing, a view
//!   left null). Once per kind, with a count if it repeats; never for an
//!   expected event.
//! - `info`, what a release build shows: what is running (build, console,
//!   title, device, the settings and switches in effect, the upscaler),
//!   milestones (the world is running, the title exited), and the periodic
//!   frame line with the presents' timing. A few dozen lines at the start,
//!   then a few lines each report.
//! - `debug`, what a diagnostics build shows: the periodic reports of
//!   counters, once-per-kind notes, the debugging switches' states, and
//!   events that come at most a few hundred times a run.
//! - `trace`: one line per object, call or frame beyond that; shown only
//!   when `LARP_LOG` asks for it.
//!
//! # Form
//!
//! - A message starts with its subject and a colon (`copy queue: ...`,
//!   `pipelines: ...`): the thing it is about, in plain words, not the
//!   module, which the target already names.
//! - Then what happened, in plain words. A report says what it counts and
//!   over what (`per frame`, `since the last line`).
//! - Every number has a label and a unit (`sent 12.3 MB/frame`,
//!   `waited 0.4 ms`); identifiers are fields (`hash=...`).
//! - No history and no commentary: no "as before", run names, or why the
//!   code is as it is. That is for comments.
//! - A count that shows a wrong premise when it is not 0 says `expected 0`.
//! - A long report continues on lines indented two spaces; no line much
//!   past 200 characters.

use std::io::Write;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// The most verbose level this build can log.
const CAP: LevelFilter = if cfg!(feature = "diagnostics") {
    LevelFilter::TRACE
} else {
    LevelFilter::INFO
};

/// The filter without `LARP_LOG`: info, and in a diagnostics build the
/// debug lines of the layer's own crates (every target starting `larp`).
const DEFAULT: &str = if cfg!(feature = "diagnostics") {
    "info,larp=debug"
} else {
    "info"
};

pub fn init() {
    let filter = std::env::var("LARP_LOG")
        .or_else(|_| std::env::var("RUST_LOG"))
        .ok()
        .and_then(|v| EnvFilter::try_new(v).ok())
        .unwrap_or_else(|| EnvFilter::new(DEFAULT));
    let _ = tracing_subscriber::registry()
        .with(CAP)
        .with(filter)
        .with(
            tracing_subscriber::fmt::layer()
                .with_target(true)
                .with_writer(Log),
        )
        .try_init();
}

/// The way to the log's own thread ([`write_aside`]).
static LINES: OnceLock<Sender<Vec<u8>>> = OnceLock::new();
/// Whether lines go to that thread now.
static ASIDE: AtomicBool = AtomicBool::new(false);
/// Lines given to it and not written yet.
static WAITING: AtomicUsize = AtomicUsize::new(0);

/// From here on a thread of its own writes the log, so that a line costs the
/// thread that logs it no wait for the disk: on a busy hard disk one write
/// held the title's submitting thread for over 200 ms. Errors are still
/// written by the thread that logs them, after the lines before them. A way
/// out of the process calls [`write_here`] first.
pub fn write_aside() {
    let (send, lines) = std::sync::mpsc::channel::<Vec<u8>>();
    if LINES.set(send).is_err() {
        return;
    }
    let started = std::thread::Builder::new().name("larp-log".into()).spawn(move || {
        for line in lines {
            let _ = std::io::stderr().write_all(&line);
            WAITING.fetch_sub(1, Ordering::Release);
        }
    });
    ASIDE.store(started.is_ok(), Ordering::Release);
}

/// The thread that logs a line writes it again: for the end of the process,
/// which can end the log's thread first. Returns once that thread has written
/// its lines, or after a second.
pub fn write_here() {
    ASIDE.store(false, Ordering::Release);
    wait_written(Duration::from_secs(1));
}

/// Waits until the log's thread has written its lines, at most `limit`.
pub fn wait_written(limit: Duration) {
    let began = Instant::now();
    while WAITING.load(Ordering::Acquire) != 0 && began.elapsed() < limit {
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Where the log's lines go: stderr, by the log's own thread or at once.
struct Log;

impl tracing_subscriber::fmt::MakeWriter<'_> for Log {
    type Writer = Line;

    fn make_writer(&self) -> Line {
        Line { error: false }
    }

    fn make_writer_for(&self, meta: &tracing::Metadata<'_>) -> Line {
        Line { error: *meta.level() == tracing::Level::ERROR }
    }
}

struct Line {
    error: bool,
}

impl Write for Line {
    fn write(&mut self, line: &[u8]) -> std::io::Result<usize> {
        if ASIDE.load(Ordering::Acquire) {
            if self.error {
                wait_written(Duration::from_millis(200));
            } else if let Some(lines) = LINES.get() {
                WAITING.fetch_add(1, Ordering::Relaxed);
                if lines.send(line.to_vec()).is_ok() {
                    return Ok(line.len());
                }
                WAITING.fetch_sub(1, Ordering::Relaxed);
            }
        }
        std::io::stderr().write_all(line)?;
        Ok(line.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_is_written_before_the_process_may_end() {
        write_aside();
        assert!(ASIDE.load(Ordering::Acquire));
        for _ in 0..100 {
            assert_eq!(Line { error: false }.write(b".").unwrap(), 1);
        }
        assert_eq!(Line { error: true }.write(b"!\n").unwrap(), 2);
        write_here();
        assert_eq!(WAITING.load(Ordering::Acquire), 0);
        assert!(!ASIDE.load(Ordering::Acquire), "later lines are written at once");
    }
}
