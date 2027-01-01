//! Reads a .skp file in a process of its own, which is this program again with a hidden
//! argument. Whatever a broken or hostile file makes of the parser - a crash, an endless
//! loop, memory without end - ends there.
//!
//! That process writes messages to its standard output: a letter, a length of eight bytes
//! and the content. It gives up when its standard input closes, so that it cannot outlive
//! the program.

use super::{MOST_FILE, Report};
use crate::doc::Doc;
use crate::import::{Progress, Trouble};
use std::alloc::{GlobalAlloc, Layout, System};
use std::ffi::OsStr;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

pub const ARGUMENT: &str = "--read-skp";
const MOST_TIME: Duration = Duration::from_secs(300);
// Large legacy SKP models can exceed 4 GiB while parsing, before conversion starts.
#[cfg(target_pointer_width = "64")]
const MOST_MEMORY: isize = 6 << 30;
#[cfg(not(target_pointer_width = "64"))]
const MOST_MEMORY: isize = 1 << 30;
/// A document longer than that could not be worked with.
const MOST_ANSWER: u64 = 2 << 30;
const STACK: usize = 64 << 20;

const PROGRESS: u8 = b'p';
const REPORT: u8 = b'r';
const DOCUMENT: u8 = b'd';
const TROUBLE: u8 = b't';
/// Exit code of a process that wanted more memory than it may have.
const NO_MEMORY: i32 = 3;

// ---- the reading process ------------------------------------------------------------------

/// The system's allocator, with a limit that is only switched on in the reading process.
/// It needs nothing from the operating system, so it is the same everywhere.
pub struct Bounded;

static LIMITED: AtomicBool = AtomicBool::new(false);
static USED: AtomicIsize = AtomicIsize::new(0);

fn take(n: isize) {
    if LIMITED.load(Ordering::Relaxed) && USED.fetch_add(n, Ordering::Relaxed) + n > MOST_MEMORY {
        // Once is enough: what runs on the way out may allocate as well.
        LIMITED.store(false, Ordering::Relaxed);
        std::process::exit(NO_MEMORY);
    }
}

// SAFETY: everything is passed on to the system's allocator unchanged.
unsafe impl GlobalAlloc for Bounded {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        take(l.size() as isize);
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        take(l.size() as isize);
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        take(-(l.size() as isize));
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        take(n as isize - l.size() as isize);
        unsafe { System.realloc(p, l, n) }
    }
}

fn say(kind: u8, body: &[u8]) {
    let mut out = std::io::stdout().lock();
    let all = out.write_all(&[kind]).and_then(|()| out.write_all(&(body.len() as u64).to_le_bytes())).and_then(|()| out.write_all(body));
    if all.and_then(|()| out.flush()).is_err() {
        // Nobody is listening any more.
        std::process::exit(1);
    }
}

/// The whole life of the reading process, if this is one.
pub fn serve(mut args: impl Iterator<Item = std::ffi::OsString>) -> bool {
    if args.next().as_deref() != Some(OsStr::new(ARGUMENT)) {
        return false;
    }
    // Ends quietly where a crash would bring up the system's own window about it.
    std::panic::set_hook(Box::new(|_| std::process::exit(2)));
    LIMITED.store(true, Ordering::Relaxed);
    _ = std::thread::Builder::new().spawn(|| {
        _ = std::io::stdin().read(&mut [0]);
        std::process::exit(1);
    });
    let path = args.next().unwrap_or_default();
    let work = std::thread::Builder::new().stack_size(STACK).spawn(move || answer(Path::new(&path)));
    _ = work.map(|w| w.join());
    true
}
fn answer(path: &Path) {
    let tell = |x: f32| say(PROGRESS, &((x * 1000.0) as u32).to_le_bytes());
    let done = load(path).and_then(|data| super::read(data, tell)).and_then(|(doc, report)| {
        let report = serde_json::to_vec(&report).map_err(|_| Trouble::Damaged)?;
        Ok((report, doc.to_json().map_err(|_| Trouble::Damaged)?))
    });
    match done {
        Ok((report, doc)) => {
            say(REPORT, &report);
            say(DOCUMENT, doc.as_bytes());
        }
        Err(e) => say(TROUBLE, &[e as u8]),
    }
}
fn load(path: &Path) -> Result<Vec<u8>, Trouble> {
    let f = std::fs::File::open(path).map_err(|_| Trouble::Unreadable)?;
    let size = f.metadata().map_err(|_| Trouble::Unreadable)?;
    if size.len() > MOST_FILE {
        return Err(Trouble::TooLarge);
    }
    let mut data = Vec::with_capacity(size.len() as usize);
    f.take(MOST_FILE).read_to_end(&mut data).map_err(|_| Trouble::Unreadable)?;
    Ok(data)
}

// ---- this side ------------------------------------------------------------------------------

/// Reads a file without ever being taken down by it.
pub fn read_file(path: &Path, progress: &Progress) -> Result<(Doc, Report), Trouble> {
    // The program's file may have been replaced by a newer one since it was started.
    let own = Path::new("/proc/self/exe");
    let own = if cfg!(target_os = "linux") && own.exists() { own.into() } else { std::env::current_exe().map_err(|_| Trouble::Unreadable)? };
    // A path that does not start with a directory means the same thing there as here.
    run(Command::new(own).arg(ARGUMENT).arg(path), progress, MOST_TIME)
}

/// Ends the process however this is left.
struct Guard(Child);

impl Drop for Guard {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}

fn run(command: &mut Command, progress: &Progress, most: Duration) -> Result<(Doc, Report), Trouble> {
    let child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
    let mut child = Guard(child.map_err(|_| Trouble::Unreadable)?);
    let mut out = child.0.stdout.take().ok_or(Trouble::Unreadable)?;
    let (send, messages) = channel();
    std::thread::Builder::new()
        .spawn(move || {
            while let Some(m) = hear(&mut out) {
                if send.send(m).is_err() {
                    return;
                }
            }
        })
        .map_err(|_| Trouble::Unreadable)?;
    let end = Instant::now() + most;
    let (mut done, mut report) = (0, None);
    loop {
        progress.at(done, 1000)?;
        match messages.recv_timeout(Duration::from_millis(50)) {
            Ok((PROGRESS, b)) => done = b.try_into().map_or(done, |b| u32::from_le_bytes(b) as usize),
            Ok((REPORT, b)) => report = Some(serde_json::from_slice::<Report>(&b).map_err(|_| Trouble::Damaged)?),
            Ok((DOCUMENT, b)) => {
                progress.at(950, 1000)?;
                let doc = std::str::from_utf8(&b).ok().and_then(|s| Doc::from_json(s).ok()).ok_or(Trouble::Damaged)?;
                return Ok((doc, report.ok_or(Trouble::Damaged)?));
            }
            Ok((_, b)) => return Err(trouble(b.first().copied())),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                // It went without a word.
                return Err(if code(&mut child.0) == Some(NO_MEMORY) { Trouble::TooLarge } else { Trouble::Damaged });
            }
        }
        if Instant::now() > end {
            return Err(Trouble::TooSlow);
        }
    }
}
/// The exit code of a process that has closed its output and is about to end.
fn code(child: &mut Child) -> Option<i32> {
    for _ in 0..100 {
        if let Ok(Some(s)) = child.try_wait() {
            return s.code();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    None
}
fn hear(out: &mut impl Read) -> Option<(u8, Vec<u8>)> {
    let mut head = [0; 9];
    out.read_exact(&mut head).ok()?;
    let n = u64::from_le_bytes(head[1..].try_into().ok()?);
    let mut body = vec![];
    (n <= MOST_ANSWER && out.take(n).read_to_end(&mut body).ok()? as u64 == n).then_some((head[0], body))
}
fn trouble(n: Option<u8>) -> Trouble {
    let all = [Trouble::TooLarge, Trouble::Unreadable, Trouble::Empty];
    all.into_iter().find(|t| Some(*t as u8) == n).unwrap_or(Trouble::Damaged)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(kind: u8, body: &[u8]) -> Vec<u8> {
        [&[kind][..], &(body.len() as u64).to_le_bytes(), body].concat()
    }

    #[test]
    fn messages_are_heard_whole_or_not_at_all() {
        let m = message(b'x', b"abc");
        assert_eq!(hear(&mut &m[..]), Some((b'x', b"abc".to_vec())));
        assert!((0..m.len()).all(|n| hear(&mut &m[..n]).is_none()));
        // A length that is not to be believed.
        assert_eq!(hear(&mut &[&[b'x'][..], &[255; 20]].concat()[..]), None);
        for t in [Trouble::TooLarge, Trouble::Unreadable, Trouble::Empty, Trouble::Damaged] {
            assert_eq!(trouble(Some(t as u8)), t);
        }
        assert_eq!(trouble(None), Trouble::Damaged);
    }

    #[cfg(unix)]
    #[test]
    fn a_process_that_misbehaves_is_ended() {
        let sh = |script: &str, secs: f64| {
            let t = Instant::now();
            let r = run(Command::new("sh").args(["-c", script]), &Progress::default(), Duration::from_secs_f64(secs));
            assert!(t.elapsed() < Duration::from_secs(20), "{script}");
            r.err()
        };
        assert_eq!(sh("exit 0", 30.0), Some(Trouble::Damaged));
        assert_eq!(sh("exit 3", 30.0), Some(Trouble::TooLarge));
        assert_eq!(sh("kill -9 $$", 30.0), Some(Trouble::Damaged));
        assert_eq!(sh("echo nonsense that is not a message at all", 30.0), Some(Trouble::Damaged));
        assert_eq!(sh("exec sleep 60", 0.2), Some(Trouble::TooSlow));
        // Writes without end.
        assert_eq!(sh("exec cat /dev/zero", 0.3), Some(Trouble::Damaged));
        let p = Progress::default();
        p.cancel();
        assert_eq!(run(Command::new("sh").args(["-c", "exec sleep 60"]), &p, MOST_TIME).err(), Some(Trouble::Cancelled));
        assert_eq!(run(&mut Command::new("/nowhere/at all"), &p, MOST_TIME).err(), Some(Trouble::Unreadable));
    }

    #[test]
    fn only_the_hidden_argument_makes_it_a_reading_process() {
        assert!(!serve(std::iter::empty()));
        assert!(!serve(["ev.skp".into()].into_iter()));
    }
}
