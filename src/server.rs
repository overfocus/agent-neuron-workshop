//! The workshop's page, on this computer only. It can press your buttons, so every request needs the token in the page's
//! address, and one that names another host is refused: another site open in the same browser can do neither.
use crate::board::{moving, no_lesson, waits};
use crate::github::GitHub;
use crate::http::read_head;
use crate::util::{Res, array, random_hex, s, sleep};
use crate::workshop::Workshop;
use serde_json::{Value, json};
use std::io::{BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const NO_GITHUB: &str = "open the workshop with --github first";

pub struct Page {
    pub url: String,
    port: u16,
    token: String,
    w: Arc<Workshop>,
    note: String,
    offers: Mutex<Vec<String>>,
    /// What the board looks like now, as every page is told.
    now: Mutex<String>,
    changed: Condvar,
    ended: AtomicBool,
}

/// Without the fields that have no value.
/// How often a page is told what it should know already.
const AGAIN: Duration = Duration::from_secs(3);

fn tidy(mut v: Value) -> Value {
    if let Some(m) = v.as_object_mut() {
        m.retain(|_, x| !x.is_null())
    }
    v
}
fn no(why: impl Into<String>) -> Value {
    json!({"ok": false, "why": why.into()})
}
fn said(r: Res<()>) -> Value {
    r.map_or_else(no, |_| json!({"ok": true}))
}
fn lines(v: &Value) -> Vec<&str> {
    v.as_str().unwrap_or("").lines().map(str::trim).filter(|l| !l.is_empty()).collect()
}

impl Page {
    pub fn serve(w: Arc<Workshop>, note: &str) -> Res<Arc<Page>> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let token = random_hex(16);
        let page = Arc::new(Page {
            url: format!("http://127.0.0.1:{port}/?t={token}"),
            port,
            token,
            offers: Mutex::new(w.offers()),
            w,
            note: note.into(),
            now: Mutex::default(),
            changed: Condvar::new(),
            ended: AtomicBool::new(false),
        });
        *page.now.lock().unwrap() = page.view();
        let me = page.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if me.over() {
                    break;
                }
                if let Ok(stream) = stream {
                    let me = me.clone();
                    std::thread::spawn(move || me.answer(stream));
                }
            }
        });
        let me = page.clone();
        std::thread::spawn(move || {
            while !me.over() {
                me.look();
                sleep(150);
            }
        });
        // Looked at again now and then, so a model that is pulled meanwhile turns up.
        let me = page.clone();
        std::thread::spawn(move || {
            let mut last = Instant::now();
            while !me.over() {
                sleep(250);
                if last.elapsed() > Duration::from_secs(10) {
                    let offers = me.w.offers();
                    *me.offers.lock().unwrap() = offers;
                    last = Instant::now();
                }
            }
        });
        Ok(page)
    }
    fn over(&self) -> bool {
        self.ended.load(Ordering::SeqCst)
    }
    pub fn close(&self) {
        if self.over() {
            return;
        }
        self.look(); // the last thing a page hears is that it is over
        let now = self.now.lock().unwrap();
        self.ended.store(true, Ordering::SeqCst);
        drop(now);
        self.changed.notify_all();
        let _ = TcpStream::connect(("127.0.0.1", self.port)); // so that the one who waits for a caller sees it
    }
    fn look(&self) {
        let view = self.view();
        let mut now = self.now.lock().unwrap();
        if *now != view {
            *now = view;
            self.changed.notify_all();
        }
    }

    fn view(&self) -> String {
        let w = &self.w;
        let state = w.state();
        let all = |what: &str| state[what].as_object().map(|m| m.values().cloned().collect::<Vec<_>>()).unwrap_or_default();
        let ideas: Vec<Value> = all("ideas")
            .iter()
            .map(|i| tidy(json!({"id": i["id"], "title": i["title"], "column": i["column"], "why": i["why"], "ask": if i["column"] == "Asking" { &i["asking"] } else { &Value::Null }})))
            .collect();
        let cards: Vec<Value> = all("cards")
            .iter()
            .map(|c| {
                let task = &c["task"];
                let asks = ["Approve", "Stuck"].contains(&s(c, "column"));
                let done = c["column"] == "Done";
                let waits = if c["column"] == "Ready" { waits(&state, c) } else { None };
                let held = w.held(c["id"].as_str());
                tidy(json!({
                    "id": c["id"], "title": c["title"], "text": c["text"], "checks": c["checks"], "priority": c["priority"], "column": c["column"], "why": if waits.is_some() { json!(waits) } else { c["why"].clone() }, "waits": waits, "tries": c["tries"], "since": c["since"],
                    "usd": (w.spent(c["id"].as_str()) - held).max(0.0), "held": held, "limit": c["limit"], "from": c["from"], "issue": c["issue"], "into": c["into"], "sentBack": c["sentBack"], "looks": crate::look::for_page(&task["look"]), "lookAt": task["look"]["commit"], "built": task["built"]["summary"], "files": task["built"]["files"], "of": c["of"], "wish": c["wish"], "branch": if done { json!(w.branch) } else { task["branch"].clone() },
                    "changed": c["commit"].is_string() || task["commit"].is_string(), "redo": asks && task.is_object() && (task["stopped"] != true || crate::board::Board::unchecked(task)), "ask": if asks { &c["asking"] } else { &Value::Null },
                }))
            })
            .collect();
        let suggestions: Vec<Value> = all("suggestions").into_iter().filter(|i| i["column"] == "Suggested").collect();
        let lessons: Vec<Value> = all("lessons").iter().map(|l| tidy(json!({"id": l["id"], "text": l["text"], "from": l["from"], "card": moving(&state, s(l, "id"))}))).collect();
        let held = w.held(None);
        // What the ready cards may cost, going by those that are done.
        let ready = cards.iter().filter(|c| c["column"] == "Ready" && !array(c, "checks").is_empty()).count();
        let costs: Vec<f64> = cards.iter().filter(|c| c["column"] == "Done").filter_map(|c| c["usd"].as_f64()).filter(|n| *n > 0.0).collect();
        let queue = w.total.filter(|_| ready > 0).map(|t| {
            let each = (!costs.is_empty()).then(|| costs.iter().sum::<f64>() / costs.len() as f64);
            json!({"cards": ready, "each": each, "left": (t - w.spent(None)).max(0.0)})
        });
        let name = w.repo.file_name().map(|n| n.to_string_lossy().into_owned());
        tidy(json!({
            "project": name, "branch": w.branch, "note": self.note, "over": w.over(), "usd": (w.spent(None) - held).max(0.0), "held": held, "before": w.before, "queue": queue, "running": w.running(), "total": w.total, "models": w.models(), "offers": *self.offers.lock().unwrap(),
            "github": w.github.get().map(|g| g.view()), "ideas": ideas, "cards": cards, "suggestions": suggestions, "lessons": lessons,
        }))
        .to_string()
    }

    fn act(&self, p: &Value) -> Value {
        let w = &self.w;
        let what = s(p, "do");
        let id = s(p, "id");
        let hub = |f: &dyn Fn(&GitHub) -> Res<Value>| w.github.get().ok_or(NO_GITHUB.to_string()).and_then(|g| f(g)).unwrap_or_else(no);
        match what {
            "idea" if s(p, "text").trim().is_empty() => return no("Say what you want first."),
            "idea" => w.idea(s(p, "text")),
            "add" => w.add(json!({"title": p["title"], "text": p["text"], "checks": lines(&p["checks"])})),
            "edit" => w.edit(json!({"id": id, "title": p["title"], "text": p["text"], "checks": lines(&p["checks"])})),
            "choose" => return said(w.choose(id, s(p, "option"))),
            "suggestion" if w.suggestion(id).is_none() => return no("that suggestion is not open any more"),
            "suggestion" => match s(p, "to") {
                "issue" => return hub(&|g| Ok(json!({"ok": true, "url": g.post(|| w.suggestion(id), |url| w.suggested(id, "posted", json!({"url": url})))?}))),
                to @ ("card" | "drop") => w.suggested(id, to, json!({"title": p["title"], "text": p["text"], "checks": lines(&p["checks"])})),
                _ => return no("no such move"),
            },
            "redo" if p["keep"] == true && no_lesson(&w.state(), "", &p["note"]).is_some() => return no(no_lesson(&w.state(), "", &p["note"]).unwrap_or_default()),
            "lesson" => {
                let to = s(p, "to");
                let why = match to {
                    "add" => no_lesson(&w.state(), "", &p["text"]),
                    "edit" => no_lesson(&w.state(), id, &p["text"]),
                    "remove" | "project" => None,
                    _ => return no("no such move"),
                };
                if let Some(why) = why {
                    return no(why);
                }
                if to != "add" && w.state()["lessons"].get(id).is_none() {
                    return no("that lesson is not there any more");
                }
                w.lesson(to, id, &p["text"])
            }
            "ready" | "back" | "drop" | "redo" | "priority" | "plan" | "anyway" => w.go_with(id, what, json!({"note": p["note"], "keep": p["keep"], "priority": p["priority"]})),
            "model" => return said(w.give(s(p, "job"), s(p, "who").trim())),
            "publish" => return hub(&|g| Ok(json!({"ok": true, "url": g.publish(s(p, "commit"))?}))),
            "latest" => return hub(&|g| Ok(json!({"ok": true, "commit": g.latest(s(p, "commit"))?}))),
            "close" => {
                let anyway = p["now"] == true;
                if let Some(c) = w.cards().iter().find(|c| !anyway && ["Building", "Review", "Landing"].contains(&s(c, "column"))) {
                    return no(format!("{} is being worked on, and what it did so far would be lost", s(c, "id")));
                }
                if !anyway && w.github.get().is_some_and(|g| g.busy()) {
                    return no("the latest from GitHub is being tested");
                }
                let w = w.clone();
                std::thread::spawn(move || {
                    sleep(100); // after the answer is out
                    w.close()
                });
            }
            _ => return no("no such move"),
        }
        json!({"ok": true})
    }

    fn answer(&self, stream: TcpStream) {
        // A page that is gone is found out when it is written to.
        let _ = self.speak(&stream);
        let _ = stream.shutdown(Shutdown::Both);
    }
    fn speak(&self, stream: &TcpStream) -> Res<()> {
        let e = |e: std::io::Error| e.to_string();
        stream.set_read_timeout(Some(Duration::from_secs(10))).map_err(e)?;
        let mut from = BufReader::new(stream);
        let mut out = stream;
        let (first, headers) = read_head(&mut from)?;
        let header = |name: &str| headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str());
        let mut words = first.split(' ');
        let (method, target) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let asked = |name: &str| query.split('&').find_map(|p| p.strip_prefix(name)?.strip_prefix('=')).unwrap_or("");
        let head = |code: &str, more: &str| format!("HTTP/1.1 {code}\r\nConnection: close\r\n{more}\r\n");
        let json = |code: &str, v: Value| {
            let text = v.to_string();
            format!("{}{text}", head(code, &format!("Content-Type: application/json\r\nContent-Length: {}\r\n", text.len())))
        };
        if header("host") != Some(&format!("127.0.0.1:{}", self.port)) || asked("t") != self.token {
            return out.write_all(json("403 Forbidden", no("open the address the terminal printed")).as_bytes()).map_err(e);
        }
        let said = match (method, path) {
            ("POST", "/do") => {
                let size: usize = header("content-length").and_then(|n| n.parse().ok()).unwrap_or(0);
                let mut body = vec![0; size.min(100_001)];
                from.read_exact(&mut body).map_err(e)?;
                let p: Value = match serde_json::from_slice(if body.is_empty() { b"{}" } else { &body }) {
                    _ if size > 100_000 => return out.write_all(json("400 Bad Request", no("too long")).as_bytes()).map_err(e),
                    Err(why) => return out.write_all(json("400 Bad Request", no(why.to_string())).as_bytes()).map_err(e),
                    Ok(p) => p,
                };
                if p["do"] != "latest" {
                    json("200 OK", self.act(&p))
                } else {
                    // The tests may take longer than a caller waits in silence. Spaces before JSON mean nothing.
                    out.write_all(head("200 OK", "Content-Type: application/json\r\n").as_bytes()).map_err(e)?;
                    let (send, done) = channel();
                    return std::thread::scope(|scope| {
                        scope.spawn(move || send.send(self.act(&p)));
                        loop {
                            match done.recv_timeout(Duration::from_secs(20)) {
                                Ok(v) => return out.write_all(v.to_string().as_bytes()).map_err(e),
                                Err(RecvTimeoutError::Timeout) => out.write_all(b" ").map_err(e)?,
                                Err(e) => return Err(e.to_string()),
                            }
                        }
                    });
                }
            }
            ("GET", "/publish" | "/latest") => {
                let g = self.w.github.get().ok_or(NO_GITHUB.to_string());
                let mut v = g.and_then(|g| if path == "/latest" { g.news() } else { g.preview() }).unwrap_or_else(no);
                if v.get("ok").is_none() {
                    v["ok"] = json!(true);
                }
                json("200 OK", v)
            }
            ("GET", "/activity") => json("200 OK", json!({"ok": true, "did": self.w.history(asked("id"))})),
            ("GET", "/look") => {
                // The card is one of ours and the picture has a number, so neither can name another file.
                let card = self.w.card(asked("id"));
                let file = asked("n").parse::<usize>().ok().filter(|n| card["task"]["look"]["pages"][n].is_object());
                let file = file.map(|n| crate::look::folder(&self.w.home, s(&card, "id")).join(format!("{n}.png")));
                let Some(bytes) = file.and_then(|f| std::fs::read(f).ok()) else { return out.write_all(json("404 Not Found", no("there is no such picture")).as_bytes()).map_err(e) };
                let more = format!("Content-Type: image/png\r\nContent-Length: {}\r\nCache-Control: private, max-age=3600\r\nX-Content-Type-Options: nosniff\r\n", bytes.len());
                out.write_all(head("200 OK", &more).as_bytes()).map_err(e)?;
                return out.write_all(&bytes).map_err(e);
            }
            ("GET", "/diff") => {
                let text = self.w.diff(asked("id")).unwrap_or_else(|e| e);
                format!("{}{text}", head("200 OK", "Content-Type: text/plain; charset=utf-8\r\nX-Content-Type-Options: nosniff\r\n"))
            }
            ("GET", "/") => format!(
                "{}{}",
                head(
                    "200 OK",
                    "Content-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'self'; img-src 'self'; frame-ancestors 'none'\r\n"
                ),
                include_str!("page.html")
            ),
            ("GET", "/view") => {
                self.look();
                let now = self.now.lock().unwrap().clone();
                format!("{}{now}", head("200 OK", "Content-Type: application/json\r\nCache-Control: no-store\r\n"))
            }
            ("GET", "/events") => {
                out.write_all(head("200 OK", "Content-Type: text/event-stream\r\nCache-Control: no-store\r\n").as_bytes()).map_err(e)?;
                let mut told = String::new();
                loop {
                    let mut now = self.now.lock().unwrap();
                    // Said again now and then: a page that missed the last thing would otherwise not hear until the next.
                    let since = Instant::now();
                    while *now == told && !self.over() && since.elapsed() < AGAIN {
                        now = self.changed.wait_timeout(now, AGAIN).unwrap().0;
                    }
                    if *now == told && self.over() {
                        return Ok(());
                    }
                    told = now.clone();
                    drop(now);
                    out.write_all(format!("data: {told}\n\n").as_bytes()).map_err(e)?;
                }
            }
            _ => json("404 Not Found", no("no such page")),
        };
        out.write_all(said.as_bytes()).map_err(e)
    }
}

/// What a command of ours asks of an open page.
pub fn ask(url: &str, method: &str, path: &str, body: Option<Value>) -> Res<Value> {
    let (port, query) = url.strip_prefix("http://127.0.0.1:").and_then(|r| r.split_once("/?")).ok_or("that is not a workshop's address")?;
    let port = port.parse().map_err(|_| "that is not a workshop's address")?;
    // It may be testing, and then says so with a space now and then.
    let (_, text) = crate::http::call(method, port, &format!("{path}?{query}"), &[], body.map(|b| b.to_string()).as_deref(), Some(Duration::from_secs(300)))?;
    serde_json::from_str(&text).map_err(|e| format!("the workshop's answer could not be read: {e}"))
}
/// The commits of a preview, a line each.
pub fn listed(p: &Value) -> String {
    array(p, "commits").iter().map(|c| format!("  {}", c.as_str().unwrap_or(""))).collect::<Vec<_>>().join("\n")
}
