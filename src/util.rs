//! Small things that every part uses: git, programs with an end, files that are never half written, JSON.
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub type Res<T> = Result<T, String>;

/// Set when the work it was given to is no longer wanted.
#[derive(Clone, Default)]
pub struct Stop(Arc<AtomicBool>);
impl Stop {
    pub fn set(&self) {
        self.0.store(true, Ordering::SeqCst)
    }
    pub fn is(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

pub fn git(cwd: &Path, args: &[&str]) -> Res<String> {
    let out = Command::new("git").arg("-C").arg(cwd).args(args).stdin(Stdio::null()).output().map_err(|e| missing("git", &e))?;
    if !out.status.success() {
        return Err(format!("git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}
/// Paths, one per file whatever its name. Give git `-z`.
pub fn paths(cwd: &Path, args: &[&str]) -> Res<Vec<String>> {
    Ok(git(cwd, args)?.split('\0').filter(|s| !s.is_empty()).map(String::from).collect())
}
pub fn missing(bin: &str, e: &std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::NotFound { format!("{bin} is not installed") } else { format!("{bin}: {e}") }
}
pub fn sleep(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms))
}
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}
pub fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut buf)).expect("the computer has random numbers");
    buf.iter().map(|b| format!("{b:02x}")).collect()
}
pub fn uuid() -> String {
    let h = random_hex(16);
    let y = ["8", "9", "a", "b"][usize::from_str_radix(&h[16..17], 16).unwrap_or(0) % 4];
    format!("{}-{}-4{}-{y}{}-{}", &h[0..8], &h[8..12], &h[13..16], &h[17..20], &h[20..32])
}

pub fn read_json(file: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(file).ok()?).ok()
}
/// Whole or not at all: whoever reads it never sees half of it.
pub fn save(file: &Path, text: &str) -> Res<()> {
    let new = format!("{}.new", file.display());
    fs::write(&new, text).and_then(|_| fs::rename(&new, file)).map_err(|e| format!("{}: {e}", file.display()))
}
pub fn save_json(file: &Path, value: &Value) -> Res<()> {
    save(file, &value.to_string())
}

/// A text of a JSON value, "" where there is none.
pub fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}
pub fn array<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key].as_array().map(Vec::as_slice).unwrap_or(&[])
}
pub fn texts(v: &Value, key: &str) -> Vec<String> {
    array(v, key).iter().filter_map(|x| x.as_str().map(String::from)).collect()
}
pub fn head(text: &str, n: usize) -> String {
    text.chars().take(n).collect()
}
pub fn dollars(n: f64) -> String {
    format!("${n:.2}")
}
pub fn on_path(bin: &str) -> Option<std::path::PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(bin)).find(|f| f.is_file())
}

pub fn kill(pid: i32, sig: i32) {
    unsafe {
        libc::kill(pid, sig);
    }
}

pub struct Ran {
    pub ok: bool,
    /// It did not get to an end of its own.
    pub late: bool,
    pub why: String,
}
pub const RUN_MS: u64 = 5 * 60_000;
const STOP_MS: u64 = 1500;
const TAIL: usize = 1500;

/// Runs a command to its end, or stops it with all that it started. `why` has the end of what it printed.
pub fn run(cwd: &Path, command: &[String], ms: u64, stop: &Stop) -> Res<Ran> {
    run_as(cwd, command, command, ms, stop, false, |_| Ok(()))
}
/// The same for a command that is started as another one (`real`), and with what `prepare` puts on it. With `alone`, nothing
/// that it started is left running after it.
pub fn run_as(cwd: &Path, command: &[String], real: &[String], ms: u64, stop: &Stop, alone: bool, prepare: impl FnOnce(&mut Command) -> Res<()>) -> Res<Ran> {
    let name = command.join(" ");
    // CI, so a test runner that would watch for changes runs once. And a `node --test` that finds NODE_TEST_CONTEXT takes
    // itself for a nested one, runs nothing and passes.
    let mut c = Command::new(&real[0]);
    c.args(&real[1..]).current_dir(cwd).env("CI", "1").env_remove("NODE_TEST_CONTEXT").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).process_group(0); // npm and make do not hand a signal on to what they run
    prepare(&mut c)?;
    let mut child = match c.spawn() {
        Ok(c) => c,
        Err(e) => return Ok(Ran { ok: false, late: true, why: format!("{name}: {}", missing(&command[0], &e)) }),
    };
    let group = -(child.id() as i32);
    let out = Arc::new(Mutex::new(Vec::<u8>::new()));
    let pipes: [Box<dyn Read + Send>; 2] = [Box::new(child.stdout.take().unwrap()), Box::new(child.stderr.take().unwrap())];
    let readers: Vec<_> = pipes
        .into_iter()
        .map(|mut pipe| {
            let out = out.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 8192];
                while let Ok(n @ 1..) = pipe.read(&mut buf) {
                    let mut o = out.lock().unwrap();
                    o.extend_from_slice(&buf[..n]);
                    let cut = o.len().saturating_sub(TAIL * 4);
                    o.drain(..cut);
                }
            })
        })
        .collect();
    let end = Instant::now() + Duration::from_millis(ms);
    let mut status = None;
    let mut late = false;
    let mut hard: Option<Instant> = None; // when the ones that do not listen are killed
    loop {
        if status.is_none() {
            status = child.try_wait().map_err(|e| format!("{name}: {e}"))?;
        }
        if status.is_some() && (hard.is_some() || readers.iter().all(|r| r.is_finished())) {
            break;
        }
        if hard.is_none() && (stop.is() || Instant::now() >= end) {
            late = !stop.is();
            kill(group, libc::SIGTERM);
            hard = Some(Instant::now() + Duration::from_millis(STOP_MS));
        }
        if hard.is_some_and(|t| Instant::now() >= t) {
            kill(group, libc::SIGKILL);
        }
        sleep(10);
    }
    if hard.is_some() || alone {
        kill(group, libc::SIGKILL);
    }
    if stop.is() {
        return Err("stopped".into());
    }
    let status = status.unwrap();
    let text = String::from_utf8_lossy(&out.lock().unwrap()).trim().to_string();
    let count = text.chars().count();
    let tail: String = text.chars().skip(count.saturating_sub(TAIL)).collect();
    let how = if late { format!("still running after {} s", ms / 1000) } else { format!("exit {}", status.code().map_or("by a signal".into(), |c| c.to_string())) };
    Ok(Ran { ok: status.success() && !late, late, why: format!("{name}: {how}\n{tail}") })
}

/// Runs a program that must not ask anything, and gives what it wrote: whether it went well, its output, its errors.
pub fn output(cwd: &Path, bin: &str, args: &[&str], input: Option<&str>, ms: u64) -> Res<(bool, String, String)> {
    let mut child = Command::new(bin)
        .args(args)
        .current_dir(cwd)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GH_PROMPT_DISABLED", "1")
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| missing(bin, &e))?;
    if let (Some(text), Some(mut pipe)) = (input, child.stdin.take()) {
        std::io::Write::write_all(&mut pipe, text.as_bytes()).map_err(|e| format!("{bin}: {e}"))?;
    }
    let read = |mut pipe: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut all = Vec::new();
            let _ = pipe.read_to_end(&mut all);
            String::from_utf8_lossy(&all).into_owned()
        })
    };
    let (out, err) = (read(Box::new(child.stdout.take().unwrap())), read(Box::new(child.stderr.take().unwrap())));
    let end = Instant::now() + Duration::from_millis(ms);
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| format!("{bin}: {e}"))? {
            break status;
        }
        if Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("{bin} did not answer in {} s", ms / 1000));
        }
        sleep(5);
    };
    Ok((status.success(), out.join().unwrap_or_default(), err.join().unwrap_or_default()))
}
