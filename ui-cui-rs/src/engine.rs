//! Running the engine: `penjing ARGS` (PENJING_BIN overrides the binary) on a worker thread per command. stdout
//! is kept for the JSON; stdout and stderr lines are cleaned (colour codes, `\r` progress lines) and, for a job
//! with a live log, queued for the UI thread. Workers never touch CUI: the UI polls `Task::done` every frame.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// stdout kept for parsing; more than this is a broken answer, not JSON worth waiting for.
const MAX_STDOUT: usize = 64 << 20;
/// A longer line is cut (a progress bar that never ends its line).
const MAX_LINE: usize = 8192;

/// How long to keep reading after the engine exited, when its pipes are still open (a helper it started).
const READ_GRACE: Duration = Duration::from_secs(2);

/// One line for the log: (from stderr, text).
pub type LogLine = (bool, String);

#[derive(Clone)]
pub struct Engine {
    bin: String,
    log: Arc<Mutex<Vec<LogLine>>>,
}

#[derive(Default)]
struct State {
    ok: bool,
    out: Vec<u8>,
    too_big: bool,
    last_out: String,
    last_err: String,
    last_any: String,
    progress: String,
}

struct Shared {
    done: AtomicBool,
    st: Mutex<State>,
}

/// A running or finished command.
pub struct Task {
    shared: Arc<Shared>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Engine {
    pub fn from_env() -> Self {
        let bin = std::env::var("PENJING_BIN").ok().filter(|b| !b.is_empty()).unwrap_or_else(|| "penjing".into());
        Self { bin, log: Arc::default() }
    }

    pub fn bin(&self) -> &str {
        &self.bin
    }

    /// Starts `penjing ARGS`. With `stream`, its lines go to the log as they come. `input` goes to its stdin
    /// (otherwise stdin is /dev/null). Arguments are passed as they are, never through a shell.
    pub fn run<S: AsRef<str>>(&self, args: &[S], stream: bool, input: Option<String>) -> Task {
        self.start(args, stream, input, None)
    }

    /// A read that changes nothing (`check`, `care`, `clean --dry-run` ...), stopped after `limit`: the engine and
    /// everything it started in its process group get SIGTERM, and the task fails with "no answer after N s".
    /// Never for a job that changes the system: stopping a package manager halfway can break it.
    pub fn read<S: AsRef<str>>(&self, args: &[S], limit: Duration) -> Task {
        self.start(args, false, None, Some(limit))
    }

    fn start<S: AsRef<str>>(&self, args: &[S], stream: bool, input: Option<String>, limit: Option<Duration>) -> Task {
        let shared = Arc::new(Shared { done: AtomicBool::new(false), st: Mutex::new(State::default()) });
        let args: Vec<String> = args.iter().map(|a| a.as_ref().to_string()).collect();
        let (bin, log, sh) = (self.bin.clone(), stream.then(|| self.log.clone()), shared.clone());
        let spawned = std::thread::Builder::new().name("penjing".into()).spawn(move || {
            let ok = work(&bin, &args, input, limit, &sh, log.as_ref());
            lock(&sh.st).ok = ok;
            sh.done.store(true, Ordering::Release);
        });
        if spawned.is_err() {
            got_line(&shared, None, true, "cannot start a thread");
            shared.done.store(true, Ordering::Release);
        }
        Task { shared }
    }

    /// The queued lines of jobs with a live log, oldest first.
    pub fn drain_log(&self) -> Vec<LogLine> {
        std::mem::take(&mut *lock(&self.log))
    }
}

fn work(
    bin: &str,
    args: &[String],
    input: Option<String>,
    limit: Option<Duration>,
    sh: &Arc<Shared>,
    log: Option<&Arc<Mutex<Vec<LogLine>>>>,
) -> bool {
    let mut cmd = Command::new(bin);
    if limit.is_some() {
        // Its own process group, so that a stop reaches the plugins it started too.
        std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    }
    // The engine's history (penjing history) records who asked: this window.
    cmd.env("PENJING_CALLER", "window");
    cmd.args(args)
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            got_line(sh, log, true, &format!("cannot run {bin}: {e}"));
            return false;
        }
    };
    let writer = match (input, child.stdin.take()) {
        (Some(text), Some(mut w)) => Some(std::thread::spawn(move || {
            let _ = w.write_all(text.as_bytes()); // dropped at the end: the engine sees the end of its input
        })),
        _ => None,
    };
    // Both pipes are read on their own threads and the worker waits for the engine itself: a helper the engine
    // leaves running (with the pipes inherited) must not keep the job "running" forever.
    let readers = Arc::new(AtomicUsize::new(0));
    let mut started = 0;
    if let Some(e) = child.stderr.take() {
        let (sh2, log2, n) = (sh.clone(), log.cloned(), readers.clone());
        started += 1;
        std::thread::spawn(move || {
            each_line(e, |l| got_line(&sh2, log2.as_ref(), true, l));
            n.fetch_add(1, Ordering::AcqRel);
        });
    }
    if let Some(out) = child.stdout.take() {
        let (sh2, log2, n) = (sh.clone(), log.cloned(), readers.clone());
        started += 1;
        std::thread::spawn(move || {
            let sh3 = sh2.clone();
            let mut keep = move |bytes: &[u8]| {
                let mut st = lock(&sh3.st);
                if st.out.len() + bytes.len() > MAX_STDOUT {
                    st.too_big = true;
                } else {
                    st.out.extend_from_slice(bytes);
                }
            };
            each_line_raw(out, &mut keep, |l| got_line(&sh2, log2.as_ref(), false, l));
            n.fetch_add(1, Ordering::AcqRel);
        });
    }
    let ok = match limit {
        None => child.wait().is_ok_and(|s| s.success()),
        Some(lim) => {
            let end = Instant::now() + lim;
            loop {
                match child.try_wait() {
                    Ok(Some(s)) => break s.success(),
                    Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(100)),
                    Ok(None) => {
                        crate::cui::os::terminate_group(child.id());
                        // An engine that ignores SIGTERM gets SIGKILL after a few seconds: the task must end.
                        let kill_at = Instant::now() + Duration::from_secs(5);
                        while matches!(child.try_wait(), Ok(None)) && Instant::now() < kill_at {
                            std::thread::sleep(Duration::from_millis(100));
                        }
                        if matches!(child.try_wait(), Ok(None)) {
                            crate::cui::os::kill_group(child.id());
                        }
                        let _ = child.wait();
                        got_line(sh, log, true, &format!("no answer after {} s, stopped", lim.as_secs()));
                        break false;
                    }
                    Err(_) => break false,
                }
            }
        }
    };
    // The engine has exited: what it wrote is in the pipes. Wait for the readers to reach the end, but only
    // briefly when something else still holds the pipes open.
    let deadline = Instant::now() + READ_GRACE;
    while readers.load(Ordering::Acquire) < started && Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    if let Some(t) = writer {
        let _ = t.join();
    }
    ok && !lock(&sh.st).too_big
}

fn each_line(r: impl Read, mut f: impl FnMut(&str)) {
    each_line_raw(r, &mut |_| {}, &mut f);
}

/// Reads `r` to the end: every chunk to `raw`, every line (cleaned of colour codes) to `line`.
fn each_line_raw(r: impl Read, raw: &mut dyn FnMut(&[u8]), mut line: impl FnMut(&str)) {
    let mut br = BufReader::new(r);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match br.by_ref().take(MAX_LINE as u64).read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                raw(&buf);
                let text = String::from_utf8_lossy(&buf);
                line(text.trim_end_matches(['\n', '\r']));
            }
        }
    }
}

fn got_line(sh: &Shared, log: Option<&Arc<Mutex<Vec<LogLine>>>>, err: bool, raw: &str) {
    let l = clean(raw);
    if l.trim().is_empty() {
        return;
    }
    {
        let mut st = lock(&sh.st);
        if err {
            st.last_err = l.clone();
            st.progress = l.clone();
        } else {
            st.last_out = l.clone();
        }
        st.last_any = l.clone();
    }
    if let Some(q) = log {
        lock(q).push((err, l));
    }
}

/// Terminal output into plain text: drop colour codes, keep only the last state of a `\r` line (curl's progress
/// bar redraws one line hundreds of times). The same as the GTK window's `clean`.
pub fn clean(line: &str) -> String {
    let last = line.rsplit('\r').find(|s| !s.trim().is_empty()).unwrap_or("");
    let mut out = String::new();
    let mut chars = last.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            for d in chars.by_ref() {
                if d.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn trim_marks(s: &str) -> &str {
    s.strip_prefix("-> ").or_else(|| s.strip_prefix("!! ")).unwrap_or(s)
}

impl Task {
    pub fn done(&self) -> bool {
        self.shared.done.load(Ordering::Acquire)
    }
    /// Exited with 0 (false while running).
    pub fn ok(&self) -> bool {
        self.done() && lock(&self.shared.st).ok
    }
    /// Everything it printed on stdout.
    pub fn stdout(&self) -> Vec<u8> {
        lock(&self.shared.st).out.clone()
    }
    /// The last line it printed on either stream, without penjing's `-> ` or `!! ` mark.
    pub fn last(&self) -> String {
        trim_marks(&lock(&self.shared.st).last_any).to_string()
    }
    /// The last line on stdout, or on stderr when stdout said nothing.
    pub fn last_stdout(&self) -> String {
        let st = lock(&self.shared.st);
        if st.last_out.is_empty() { st.last_err.clone() } else { st.last_out.clone() }
    }
    /// The last stderr line so far (what a long read says about its progress).
    pub fn progress(&self) -> String {
        lock(&self.shared.st).progress.clone()
    }
}

/// Whether a line of the log tells of an error: Penjing's own mark, or one of the words, unless it counts none
/// ("0 failed") or is part of a name ("libgpg-error").
pub fn says_error(line: &str) -> bool {
    let in_name = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
    line.starts_with("!!")
        || ["error", "errors", "failed"].iter().any(|word| {
            line.match_indices(word).any(|(at, _)| {
                let (before, after) = (&line[..at], &line[at + word.len()..]);
                let last = before.trim_end().rsplit(|c: char| c.is_whitespace() || "(,;:".contains(c)).next();
                !before.ends_with(in_name) && !after.starts_with(in_name) && !matches!(last, Some("0" | "no" | "No"))
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_drops_colour_and_progress() {
        assert_eq!(clean("\x1b[1;32mok\x1b[0m done"), "ok done");
        assert_eq!(clean("10%\r50%\r100%\r   "), "100%");
        assert_eq!(clean("plain"), "plain");
    }

    fn sh() -> Engine {
        Engine { bin: "sh".into(), log: Arc::default() }
    }

    fn wait(t: &Task, secs: u64) -> bool {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(secs);
        while !t.done() && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        t.done()
    }

    #[test]
    fn output_input_and_exit_status() {
        let e = sh();
        let t = e.run(&["-c", "cat; echo '-> it worked' >&2"], true, Some("{\"a\":1}\n".into()));
        assert!(wait(&t, 10));
        assert!(t.ok());
        assert_eq!(t.stdout(), b"{\"a\":1}\n");
        // stdout and stderr are read on two threads: which line comes first between them is not fixed.
        assert_eq!(t.progress(), "-> it worked");
        let mut log = e.drain_log();
        log.sort();
        assert_eq!(log, vec![(false, "{\"a\":1}".to_string()), (true, "-> it worked".to_string())]);
        let f = e.run(&["-c", "exit 3"], false, None);
        assert!(wait(&f, 10) && !f.ok());
        let missing = Engine { bin: "/no/such/penjing".into(), log: Arc::default() }.run(&["x"], false, None);
        assert!(wait(&missing, 10) && !missing.ok());
        assert!(missing.last().starts_with("cannot run"));
    }

    #[test]
    fn a_helper_holding_the_pipes_does_not_keep_the_job_running() {
        // The engine exits at once but leaves a process with its stdout and stderr open for 30 s.
        let t = sh().run(&["-c", "echo '{}'; sleep 30 & exit 0"], false, None);
        assert!(wait(&t, 2 + READ_GRACE.as_secs() + 2), "still running after the engine exited");
        assert!(t.ok());
        assert_eq!(t.stdout(), b"{}\n");
    }

    #[test]
    fn a_read_that_hangs_is_stopped_with_what_it_started() {
        let mark = format!("/tmp/penjing-cui-read-{}", std::process::id());
        // The engine starts a child that would write the mark after 3 s; both are stopped at 1 s.
        let t = sh().read(&["-c", &format!("(sleep 3; touch {mark}) & sleep 30")], Duration::from_secs(1));
        assert!(wait(&t, 1 + READ_GRACE.as_secs() + 3), "the read was not stopped");
        assert!(!t.ok());
        assert_eq!(t.last(), "no answer after 1 s, stopped");
        std::thread::sleep(Duration::from_secs(3));
        assert!(!std::path::Path::new(&mark).exists(), "the engine's child outlived the stop");
        // One that ignores SIGTERM is killed.
        let stubborn = sh().read(&["-c", "trap '' TERM; sleep 30"], Duration::from_secs(1));
        assert!(wait(&stubborn, 1 + 5 + READ_GRACE.as_secs() + 2), "a read that ignores SIGTERM kept running");
        let fast = sh().read(&["-c", "echo '{}'"], Duration::from_secs(5));
        assert!(wait(&fast, 5) && fast.ok());
    }

    #[test]
    fn marks_are_trimmed() {
        assert_eq!(trim_marks("-> Stopped Firefox"), "Stopped Firefox");
        assert_eq!(trim_marks("!! failed"), "failed");
        assert_eq!(trim_marks("x -> y"), "x -> y");
    }

    #[test]
    fn a_count_of_no_errors_is_not_an_error() {
        for good in [
            "run-gates: 10 passed, 0 failed, 0 skipped in 261.65s.",
            "found 0 errors (0 failed)",
            "Finished, no errors.",
            "Compiling thiserror v2.0.17",
            "libgpg-error 1.51-1.fc45 -> 1.52-1.fc45",
        ] {
            assert!(!says_error(good), "{good}");
        }
        for bad in [
            "!! npm: exit 1",
            "run-gates: 0 passed, 10 failed, 0 skipped",
            "0 failed to start, 1 failed to stop",
            "error[E0308]: mismatched types",
            "npm error code EACCES",
            "Downloading 2.0 failed",
            "Downloading...failed",
            "2 errors",
        ] {
            assert!(says_error(bad), "{bad}");
        }
    }
}
