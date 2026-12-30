//! What a card's pages look like: the project's own app is started, its pages are opened in the Chrome of this computer at the
//! width of a phone and of a desktop, and what is seen and what goes wrong there is kept, for the check and for you.
//!
//! It only looks: nothing is clicked or typed. The agents never have the browser. `factory.json` says how the app is started
//! and which pages count, so only a person decides that. Chrome gets a new, empty profile each time, never yours, and is
//! spoken to over a pipe, so no port of it is open.
use crate::live::Live;
use crate::lock::{edited, untracked};
use crate::project::Page;
use crate::util::{Res, Stop, array, git, head, kill, missing, on_path, s, sleep, texts, uuid};
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long the app may take to answer, one page to load, and all of it together.
const START: Duration = Duration::from_secs(90);
const LOAD: Duration = Duration::from_secs(30);
const ALL: Duration = Duration::from_secs(240);
/// What a page still does once it has loaded.
const SETTLE: Duration = Duration::from_millis(1000);
const STOP_MS: u64 = 1500;
const WIDTHS: [(&str, i64, i64); 2] = [("phone", 390, 844), ("desktop", 1280, 800)];
/// A picture is no taller than this, or nobody could read it.
const TALL: i64 = 1600;
const ERRORS: usize = 10;

pub enum Looked {
    /// { commit, pages: [{ path, on, file, status, errors, wide, cut, slow }] }
    Seen(Value),
    /// The app of this change does not start.
    Broken(String),
    /// It could not be looked at here, and that says nothing about the change.
    Setup(String),
}

/// Where the pictures of a card are. Only the last look at it is kept.
pub fn folder(home: &Path, card: &str) -> PathBuf {
    home.join("looks").join(card)
}

pub fn chrome() -> Option<PathBuf> {
    if let Some(own) = std::env::var_os("CHROME").filter(|c| !c.is_empty()) {
        return Some(PathBuf::from(own)).filter(|p| p.is_file());
    }
    let mac = ["Google Chrome", "Chromium", "Microsoft Edge", "Brave Browser"].map(|n| format!("Applications/{n}.app/Contents/MacOS/{n}"));
    let there = mac.iter().flat_map(|m| [Path::new("/").join(m), crate::home::user().join(m)]).find(|p| p.is_file());
    there.or_else(|| ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser", "microsoft-edge"].iter().find_map(|b| on_path(b)))
}

/// `localhost` may be either of the two, and an app often listens on one of them only.
fn answers(port: u16) -> bool {
    let here = [IpAddr::V4(Ipv4Addr::LOCALHOST), IpAddr::V6(Ipv6Addr::LOCALHOST)];
    here.iter().any(|ip| TcpStream::connect_timeout(&SocketAddr::new(*ip, port), Duration::from_millis(300)).is_ok())
}

/// The app, with all that it started. It ends when this is dropped.
struct App {
    child: Child,
    said: Arc<Mutex<Vec<u8>>>,
}
impl App {
    fn start(cwd: &Path, page: &Page) -> Res<App> {
        let mut child = Command::new(&page.start[0])
            .args(&page.start[1..])
            .current_dir(cwd)
            .envs([("CI", "true"), ("BROWSER", "none")])
            .env("PORT", page.port.to_string())
            .env_remove("WORKSHOP")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()
            .map_err(|e| missing(&page.start[0], &e))?;
        let said: Arc<Mutex<Vec<u8>>> = Arc::default();
        let pipes: [Box<dyn Read + Send>; 2] = [Box::new(child.stdout.take().unwrap()), Box::new(child.stderr.take().unwrap())];
        for mut pipe in pipes {
            let said = said.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                while let Ok(n @ 1..) = pipe.read(&mut buf) {
                    let mut all = said.lock().unwrap();
                    all.extend_from_slice(&buf[..n]);
                    let cut = all.len().saturating_sub(6000);
                    all.drain(..cut);
                }
            });
        }
        Ok(App { child, said })
    }
    fn tail(&self) -> String {
        let text = String::from_utf8_lossy(&self.said.lock().unwrap()).trim().to_string();
        let skip = text.chars().count().saturating_sub(1500);
        text.chars().skip(skip).collect()
    }
}
impl Drop for App {
    fn drop(&mut self) {
        let group = -(self.child.id() as i32);
        kill(group, libc::SIGTERM);
        let hard = Instant::now() + Duration::from_millis(STOP_MS);
        // Signal 0 finds out whether any of them is left.
        while Instant::now() < hard {
            let _ = self.child.try_wait();
            if unsafe { libc::kill(group, 0) } != 0 {
                return;
            }
            sleep(20);
        }
        kill(group, libc::SIGKILL);
        let _ = self.child.wait();
    }
}

/// A Chrome without a window. It reads commands from its descriptor 3 and answers on 4, each ended by a zero byte.
struct Chrome {
    child: Child,
    to: File,
    from: Receiver<Value>,
    asked: i64,
    /// What it told besides answers, since it was last read.
    events: Vec<Value>,
    profile: PathBuf,
    until: Instant,
    stop: Stop,
}
fn pipe() -> Res<(OwnedFd, OwnedFd)> {
    let mut fds = [0; 2];
    if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
        return Err(format!("no pipe: {}", std::io::Error::last_os_error()));
    }
    // Else another program that is started meanwhile would hold it open.
    fds.iter().for_each(|fd| unsafe {
        libc::fcntl(*fd, libc::F_SETFD, libc::FD_CLOEXEC);
    });
    Ok(unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) })
}
/// What Chrome says goes into this file of its profile, and away with it.
const SAYS: &str = "workshop-says.txt";
impl Chrome {
    fn start(bin: &Path, profile: PathBuf, until: Instant, stop: &Stop) -> Res<Chrome> {
        let ((its_in, to), (from, its_out)) = (pipe()?, pipe()?);
        let (r, w) = (its_in.as_raw_fd(), its_out.as_raw_fd());
        fs::create_dir_all(&profile).map_err(|e| format!("{}: {e}", profile.display()))?;
        let says = File::create(profile.join(SAYS)).map_err(|e| e.to_string())?;
        let mut c = Command::new(bin);
        c.args(["--headless=new", "--remote-debugging-pipe", "--no-first-run", "--no-default-browser-check", "--disable-extensions", "--disable-background-networking", "--disable-sync"])
            .args(["--use-mock-keychain", "--password-store=basic", "--mute-audio", "--hide-scrollbars"])
            .arg(format!("--user-data-dir={}", profile.display()))
            .env_remove("WORKSHOP")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(says)
            .process_group(0);
        // Out of the way first: one of the two may be 3 or 4 itself. Only calls that are allowed between fork and exec.
        unsafe {
            c.pre_exec(move || {
                let (r, w) = (libc::fcntl(r, libc::F_DUPFD_CLOEXEC, 10), libc::fcntl(w, libc::F_DUPFD_CLOEXEC, 10));
                if r < 0 || w < 0 || libc::dup2(r, 3) < 0 || libc::dup2(w, 4) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = c.spawn().map_err(|e| format!("{}: {e}", bin.display()))?;
        drop((its_in, its_out));
        let (send, lines) = channel();
        std::thread::spawn(move || {
            let mut from = BufReader::new(File::from(from));
            let mut buf = Vec::new();
            while matches!(from.read_until(0, &mut buf), Ok(1..)) {
                if serde_json::from_slice(&buf[..buf.len() - 1]).is_ok_and(|v| send.send(v).is_err()) {
                    break;
                }
                buf.clear();
            }
        });
        Ok(Chrome { child, to: File::from(to), from: lines, asked: 0, events: Vec::new(), profile, until, stop: stop.clone() })
    }
    /// Why it ended, in its own words: as root on Linux, or without a library it needs, it does not start at all.
    fn ended(&self) -> String {
        let said = fs::read(self.profile.join(SAYS)).unwrap_or_default();
        let said = String::from_utf8_lossy(&said);
        let last: String = said.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("").chars().take(300).collect();
        if last.is_empty() { "Chrome ended by itself".into() } else { format!("Chrome ended by itself: {last}") }
    }
    /// The next thing it says, or none in that time.
    fn next(&mut self, wait: Duration) -> Res<Option<Value>> {
        let end = Instant::now() + wait;
        loop {
            if self.stop.is() {
                return Err("stopped".into());
            }
            if Instant::now() > self.until {
                return Err(format!("looking took longer than {} s", ALL.as_secs()));
            }
            let left = end.saturating_duration_since(Instant::now());
            match self.from.recv_timeout(left.min(Duration::from_millis(100))) {
                Ok(v) => return Ok(Some(v)),
                Err(RecvTimeoutError::Disconnected) => return Err(self.ended()),
                Err(RecvTimeoutError::Timeout) if left.is_zero() => return Ok(None),
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }
    fn tell(&mut self, tab: &str, method: &str, params: Value) -> Res<i64> {
        self.asked += 1;
        let mut m = json!({"id": self.asked, "method": method, "params": params});
        if !tab.is_empty() {
            m["sessionId"] = json!(tab);
        }
        self.to.write_all(format!("{m}\0").as_bytes()).map_err(|e| format!("Chrome: {e}"))?;
        Ok(self.asked)
    }
    fn heard(&mut self, m: Value) -> Res<()> {
        // A page that asks something waits for the answer, and nobody is there.
        if m["method"] == "Page.javascriptDialogOpening" {
            self.tell(s(&m, "sessionId"), "Page.handleJavaScriptDialog", json!({"accept": true}))?;
        }
        self.events.push(m);
        Ok(())
    }
    fn ask(&mut self, tab: &str, method: &str, params: Value) -> Res<Value> {
        let id = self.tell(tab, method, params)?;
        let end = Instant::now() + LOAD;
        while Instant::now() < end {
            let Some(mut m) = self.next(end.saturating_duration_since(Instant::now()))? else { break };
            if m["id"] == id {
                return if m["error"].is_object() { Err(format!("Chrome: {method}: {}", s(&m["error"], "message"))) } else { Ok(m["result"].take()) };
            }
            self.heard(m)?;
        }
        Err(format!("Chrome did not answer {method}"))
    }

    /// One page at one width, in a tab of its own.
    fn see(&mut self, url: &str, (on, width, height): (&str, i64, i64), file: &Path) -> Res<Value> {
        let target = self.ask("", "Target.createTarget", json!({"url": "about:blank"}))?;
        let target = s(&target, "targetId").to_string();
        let tab = self.ask("", "Target.attachToTarget", json!({"targetId": target, "flatten": true}))?;
        let tab = s(&tab, "sessionId").to_string();
        self.events.clear();
        for what in ["Page.enable", "Runtime.enable", "Log.enable", "Network.enable"] {
            self.ask(&tab, what, json!({}))?;
        }
        self.ask(&tab, "Emulation.setDeviceMetricsOverride", json!({"width": width, "height": height, "deviceScaleFactor": 1, "mobile": on == "phone"}))?;
        // Else a picture may be of something halfway.
        self.ask(&tab, "Emulation.setEmulatedMedia", json!({"features": [{"name": "prefers-reduced-motion", "value": "reduce"}]}))?;
        let went = self.ask(&tab, "Page.navigate", json!({"url": url}))?;
        let end = Instant::now() + LOAD;
        let loaded = |events: &[Value]| events.iter().any(|e| e["method"] == "Page.loadEventFired");
        while !loaded(&self.events) && Instant::now() < end && s(&went, "errorText").is_empty() {
            if let Some(m) = self.next(end.saturating_duration_since(Instant::now()))? {
                self.heard(m)?;
            }
        }
        let slow = !loaded(&self.events);
        let rest = Instant::now() + SETTLE;
        while let Some(m) = self.next(rest.saturating_duration_since(Instant::now()))? {
            self.heard(m)?;
        }
        let size = self.ask(&tab, "Page.getLayoutMetrics", json!({}))?["cssContentSize"].take();
        let (w, h) = (size["width"].as_f64().unwrap_or(0.0).ceil() as i64, size["height"].as_f64().unwrap_or(0.0).ceil() as i64);
        let clip = json!({"x": 0, "y": 0, "width": width, "height": h.clamp(height, TALL), "scale": 1});
        let shot = self.ask(&tab, "Page.captureScreenshot", json!({"format": "png", "captureBeyondViewport": true, "clip": clip}))?;
        fs::write(file, base64(s(&shot, "data"))).map_err(|e| format!("{}: {e}", file.display()))?;
        let (status, mut errors) = wrong(&self.events, &tab, s(&went, "frameId"));
        if !s(&went, "errorText").is_empty() {
            errors.insert(0, format!("The page did not open: {}", s(&went, "errorText")));
        }
        self.ask("", "Target.closeTarget", json!({"targetId": target}))?;
        Ok(json!({"on": on, "file": file, "status": status, "errors": errors, "wide": w > width, "cut": h > TALL, "slow": slow}))
    }
}
impl Drop for Chrome {
    fn drop(&mut self) {
        let _ = self.tell("", "Browser.close", json!({}));
        let hard = Instant::now() + Duration::from_millis(STOP_MS);
        while Instant::now() < hard && matches!(self.child.try_wait(), Ok(None)) {
            sleep(20);
        }
        kill(-(self.child.id() as i32), libc::SIGKILL);
        let _ = self.child.wait();
        // Ours, and made for this one look. A helper of it may write a last file while it goes.
        for _ in 0..5 {
            if fs::remove_dir_all(&self.profile).is_ok() || !self.profile.exists() {
                break;
            }
            sleep(100);
        }
    }
}

/// The status of the page itself, and what went wrong while it was open, each once.
fn wrong(events: &[Value], tab: &str, frame: &str) -> (Option<i64>, Vec<String>) {
    let (mut status, mut errors) = (None, Vec::<String>::new());
    for e in events.iter().filter(|e| e["sessionId"] == tab) {
        let p = &e["params"];
        let what = match s(e, "method") {
            "Network.responseReceived" if p["type"] == "Document" && p["frameId"] == frame => {
                status = p["response"]["status"].as_i64();
                continue;
            }
            "Runtime.exceptionThrown" => {
                let d = &p["exceptionDetails"];
                d["exception"]["description"].as_str().unwrap_or(s(d, "text")).to_string()
            }
            "Runtime.consoleAPICalled" if p["type"] == "error" => array(p, "args")
                .iter()
                .map(|a| a["value"].as_str().map(String::from).or(a["description"].as_str().map(String::from)).unwrap_or_else(|| a["value"].to_string()))
                .collect::<Vec<_>>()
                .join(" "),
            // Among them each file that could not be loaded.
            "Log.entryAdded" if p["entry"]["level"] == "error" => format!("{} {}", s(&p["entry"], "text"), s(&p["entry"], "url")),
            _ => continue,
        };
        let what = head(what.split_whitespace().collect::<Vec<_>>().join(" ").as_str(), 300);
        // Every browser asks for one, and few projects under way have it.
        if !what.is_empty() && !what.ends_with("/favicon.ico") && !errors.contains(&what) && errors.len() < ERRORS {
            errors.push(what);
        }
    }
    (status, errors)
}

pub fn base64(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut n) = (0u32, 0);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        bits = bits << 6 | v as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    out
}

/// Starts the app of the commit in `cwd`, looks at its pages, and ends it again.
pub fn look(home: &Path, card: &str, cwd: &Path, commit: &str, page: &Page, stop: &Stop) -> Res<Looked> {
    let live = Live::begin(home, card, "look", &page.start.join(" "), None);
    let done = seen(home, card, cwd, commit, page, stop);
    match &done {
        Ok(Looked::Broken(why) | Looked::Setup(why)) | Err(why) => live.failed(why),
        Ok(Looked::Seen(_)) => {}
    }
    done
}
fn seen(home: &Path, card: &str, cwd: &Path, commit: &str, page: &Page, stop: &Stop) -> Res<Looked> {
    let Some(bin) = chrome() else {
        return Ok(Looked::Setup("its pages could not be looked at: no Chrome was found on this computer. Install it, or name one in CHROME".into()));
    };
    // What answers there would be taken for this change.
    if answers(page.port) {
        return Ok(Looked::Setup(format!("its pages could not be looked at: something else already answers on port {}. Stop that, or give the app another port in factory.json", page.port)));
    }
    let to = folder(home, card);
    if to.exists() {
        fs::remove_dir_all(&to).map_err(|e| format!("{}: {e}", to.display()))?;
    }
    crate::home::private_dir(&to)?;
    let until = Instant::now() + ALL;
    let clean = edited(cwd)?.is_empty();
    let before = untracked(cwd)?;
    let looked = || -> Res<Looked> {
        let mut app = match App::start(cwd, page) {
            Ok(app) => app,
            Err(why) => return Ok(Looked::Setup(format!("the app could not be started: {why}"))),
        };
        let name = page.start.join(" ");
        let end = Instant::now() + START;
        while !answers(page.port) {
            if stop.is() {
                return Err("stopped".into());
            }
            if let Some(status) = app.child.try_wait().map_err(|e| e.to_string())? {
                sleep(100); // its last words
                return Ok(Looked::Broken(format!("the app does not start. {name}: it ended with {}\n{}", status.code().map_or("a signal".into(), |c| c.to_string()), app.tail())));
            }
            if Instant::now() > end {
                return Ok(Looked::Broken(format!("the app does not start. {name}: nothing answered on port {} in {} s\n{}", page.port, START.as_secs(), app.tail())));
            }
            sleep(100);
        }
        let mut chrome = Chrome::start(&bin, home.join(format!("chrome-{}", uuid())), until, stop)?;
        let mut pages = Vec::new();
        for path in &page.look {
            for width in WIDTHS {
                let mut p = chrome.see(&format!("{}{path}", page.url), width, &to.join(format!("{}.png", pages.len())))?;
                p["path"] = json!(path);
                pages.push(p);
            }
        }
        Ok(Looked::Seen(json!({"commit": commit, "pages": pages})))
    };
    let said = match looked() {
        Err(why) if !stop.is() => Ok(Looked::Setup(format!("its pages could not be looked at: {why}"))),
        said => said,
    };
    // Some apps rewrite a file of the project when they start. It was as committed before, so it can be again.
    if clean {
        let changed = edited(cwd)?;
        if !changed.is_empty() {
            let literal: Vec<String> = changed.iter().map(|f| format!(":(literal){f}")).collect();
            git(cwd, &["checkout", "-q", "HEAD", "--"].into_iter().chain(literal.iter().map(String::as_str)).collect::<Vec<_>>())?;
        }
    }
    let left: Vec<String> = untracked(cwd)?.into_iter().filter(|f| !before.contains(f)).collect();
    if !left.is_empty() {
        eprintln!("{card}: starting the app left files that git does not ignore: {}", left.join(", "));
    }
    said
}

/// What a person reads under each picture.
pub fn for_page(look: &Value) -> Vec<Value> {
    array(look, "pages")
        .iter()
        .map(|p| {
            let mut notes = Vec::new();
            if let Some(n) = p["status"].as_i64().filter(|n| *n >= 400) {
                notes.push(format!("answered {n}"));
            }
            for (key, what) in [("wide", "wider than the screen"), ("slow", "did not finish loading"), ("cut", "longer than shown")] {
                if p[key] == true {
                    notes.push(what.into());
                }
            }
            json!({"title": format!("{} on a {}", s(p, "path"), s(p, "on")), "notes": notes, "errors": texts(p, "errors")})
        })
        .collect()
}
