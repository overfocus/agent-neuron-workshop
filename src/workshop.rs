//! A workshop that is open: one live run of the network on one project, and what a page or a test can do with it.
use crate::agent::Shop;
use crate::board::{due, fresh_state, under_way};
use crate::github::GitHub;
use crate::home::exe;
use crate::models;
use crate::project::project;
use crate::util::{Res, array, git, kill, now, read_json, s, sleep};
use crate::watch::{Watch, lost};
use crate::{http, live, purse};
use rust_engine::{host, run, trace};
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

pub struct Options {
    /// A checkout of the project.
    pub repo: PathBuf,
    /// A folder of ours: the board, the cards' folders, the run.
    pub home: PathBuf,
    /// The project branch, made from what is checked out if there is none.
    pub branch: String,
    /// What is run as Claude Code. It has no default, so that nobody pays for Claude by accident.
    pub claude: Vec<String>,
    pub tries: i64,
    pub limit: f64,
    /// Dollars for everything together, planning included; without it only the cards have a limit.
    pub total: Option<f64>,
    /// The file with agents of yours.
    pub agents: PathBuf,
    /// The neuron file that is told when the run asks you something (docs/NOTIFY.md).
    pub notify: Option<PathBuf>,
    /// A notice says which card it is about and what is asked.
    pub notify_text: bool,
}
impl Default for Options {
    fn default() -> Options {
        Options {
            repo: ".".into(),
            home: PathBuf::new(),
            branch: "workshop".into(),
            claude: vec![],
            tries: 3,
            limit: 3.0,
            total: None,
            agents: models::agents_file(),
            notify: None,
            notify_text: false,
        }
    }
}

/// The network files of a run, with this program as every neuron. The answer is the one that holds the others. It is named
/// after the project too, so that a notice says which workshop it is from.
fn networks(home: &Path, project: &str) -> Res<PathBuf> {
    let me = json!(exe()).to_string();
    let called = json!(format!("Workshop: {project}").chars().take(64).collect::<String>()).to_string();
    let files = [
        ("build.network.json", include_str!("../network/build.network.json")),
        ("review.network.json", include_str!("../network/review.network.json")),
        ("workshop.network.json", include_str!("../network/workshop.network.json")),
    ];
    for (name, text) in files {
        fs::write(home.join(name), text.replace("\"WORKSHOP_EXE\"", &me).replace("\"name\": \"workshop\"", &format!("\"name\": {called}"))).map_err(|e| format!("{name}: {e}"))?;
    }
    Ok(home.join("workshop.network.json"))
}

/// `neuron-workshop engine <network> <stream> <inner stream> [<notifier> [text]]`: the agent-neuron engine, which is part of this program. What
/// comes on standard input is a signal a line, and the run ends with it.
pub fn engine(network: &str, stream: &str, inside: &str, notify: &str, text: bool) -> Res<()> {
    host::install_signal_teardown();
    let outer = trace::Stream::open(stream)?;
    let inner = trace::Stream::open_gz_as(inside, "the inspection stream")?;
    let (o, i) = (outer.clone(), inner.clone());
    let opts = run::RunOpts {
        notify: (!notify.is_empty()).then(|| notify.to_string()),
        notify_text: text,
        inputs: run::LIVE.into(),
        ping_every: 10_000,
        grants: None,
        asks: None,
        run_file: None,
        peers: None,
        confine: None,
        at_once: None,
        result: false,
        journal: None,
    };
    let ran = run::run_inspected(network, &opts, Some(Box::new(move |e| o.emit(&e))), Some((vec!["build".into(), "review".into()], Box::new(move |e| i.emit(&e)))));
    for s in [&outer, &inner] {
        s.finish();
    }
    ran.map(|_| ())
}

/// A file of JSON lines as it grows: each call gives the new ones.
struct Tail {
    file: PathBuf,
    at: u64,
    rest: Vec<u8>,
}
impl Tail {
    fn next(&mut self) -> Vec<Value> {
        let Ok(mut f) = fs::File::open(&self.file) else { return vec![] };
        if f.seek(SeekFrom::Start(self.at)).is_err() {
            return vec![];
        }
        self.at += f.read_to_end(&mut self.rest).unwrap_or(0) as u64;
        let end = self.rest.iter().rposition(|b| *b == b'\n').map_or(0, |n| n + 1);
        let whole: Vec<u8> = self.rest.drain(..end).collect();
        whole.split(|b| *b == b'\n').filter_map(|l| serde_json::from_slice(l).ok()).collect()
    }
}

pub struct Workshop {
    pub repo: PathBuf,
    pub home: PathBuf,
    pub branch: String,
    pub total: Option<f64>,
    /// What had been spent when it was opened: the limit is on what comes after.
    pub before: f64,
    pub github: OnceLock<Arc<GitHub>>,
    agents: PathBuf,
    input: Mutex<ChildStdin>,
    /// The engine's desk: where a person's answers go in.
    desk: (u16, String),
    pid: i32,
    over: Arc<AtomicBool>,
    log: Arc<Mutex<String>>,
}

impl Workshop {
    pub fn open(o: Options) -> Res<Arc<Workshop>> {
        if o.claude.is_empty() {
            return Err("say which `claude` to run: the scripted one, or the real one, which costs money".into());
        }
        if ["main", "master"].contains(&o.branch.as_str()) {
            return Err(format!("the project branch cannot be {}", o.branch));
        }
        let repo = PathBuf::from(git(&o.repo, &["rev-parse", "--show-toplevel"])?);
        fs::create_dir_all(o.home.join("work")).map_err(|e| format!("{}: {e}", o.home.display()))?;
        let home = fs::canonicalize(&o.home).map_err(|e| e.to_string())?;
        let at = format!("refs/heads/{}", o.branch);
        if git(&repo, &["rev-parse", "--verify", "-q", &at]).is_err() {
            git(&repo, &["branch", &o.branch])?;
        }
        // Cards start from this branch, so what counts is how it says the project is tested.
        project(&repo, &at).map_err(|e| format!("on the branch \"{}\", {e}", o.branch))?;

        let (stream, inside) = (home.join("stream.jsonl"), home.join("inside.jsonl"));
        for f in [&stream, &inside] {
            let _ = fs::remove_file(f);
        }
        let shop = Shop { repo: repo.clone(), home: home.clone(), branch: o.branch.clone(), tries: o.tries, limit: o.limit, claude: o.claude, total: o.total, agents: o.agents.clone() };
        let name = repo.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut child = Command::new(exe())
            .arg("engine")
            .args([&networks(&home, &name)?, &stream, &inside])
            .args(&o.notify)
            .args((o.notify.is_some() && o.notify_text).then_some("text"))
            .current_dir(&home)
            .env("WORKSHOP", shop.to_json().to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("the engine could not start: {e}"))?;
        let pid = child.id() as i32;
        let input = Mutex::new(child.stdin.take().unwrap());
        let (over, log) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(String::new())));

        let (send, desk) = channel();
        let (err, kept, ended) = (child.stderr.take().unwrap(), log.clone(), over.clone());
        std::thread::spawn(move || {
            for l in BufReader::new(err).lines().map_while(Result::ok) {
                if let Some(url) = l.strip_prefix("desk: ") {
                    let _ = send.send(url.trim().to_string());
                    continue;
                }
                if l.starts_with("notify failed:") {
                    eprintln!("{l}"); // you were not told, so it is said where you can find it
                }
                let mut log = kept.lock().unwrap();
                *log += &format!("{l}\n");
                let count = log.chars().count();
                if count > 4000 {
                    *log = log.chars().skip(count - 4000).collect();
                }
            }
            let _ = child.wait();
            ended.store(true, Ordering::SeqCst);
        });
        let Ok(url) = desk.recv() else { return Err(format!("the engine ended: {}", log.lock().unwrap().trim())) };
        let desk = url
            .strip_prefix("http://127.0.0.1:")
            .and_then(|r| r.split_once("/?token="))
            .and_then(|(p, t)| Some((p.parse().ok()?, t.to_string())))
            .ok_or("the engine's desk is not where it should be")?;

        let before = purse::spent(&home, None);
        let w = Arc::new(Workshop { before, repo, home, branch: o.branch, total: o.total, github: OnceLock::new(), agents: o.agents, input, desk, pid, over, log });
        // What was under way when the workshop was closed.
        for it in under_way(&w.state()) {
            w.send("watch", lost(&it, "closed", "workshop", None));
        }
        let me = w.clone();
        std::thread::spawn(move || me.follow(stream, inside));
        Ok(w)
    }

    fn follow(&self, stream: PathBuf, inside: PathBuf) {
        let tail = |file| Tail { file, at: 0, rest: vec![] };
        let (mut outer, mut inner) = (tail(stream), tail(inside));
        let mut watch = Watch::default();
        let mut nudged = 0;
        while !self.over() {
            let new = outer.next(); // read first: what failed inside was written before what it made fail out here
            for e in inner.next() {
                watch.inside(&e);
            }
            for e in new {
                if let Some(p) = watch.seen(&e, || self.state()) {
                    self.send("watch", p);
                }
            }
            // The engine starts nothing by itself. So when there is room and a card is ready, the board is told to take it.
            if due(&self.state()).is_some() && now() - nudged > 500 {
                nudged = now();
                self.send("watch", json!({"next": true}));
            }
            sleep(100);
        }
    }

    fn send(&self, source: &str, payload: Value) {
        // If the engine has ended this fails, and `over` says so.
        let _ = writeln!(self.input.lock().unwrap(), "{}", json!({"source": source, "payload": payload}));
    }
    pub fn over(&self) -> bool {
        self.over.load(Ordering::SeqCst)
    }
    pub fn wait(&self) {
        while !self.over() {
            sleep(20);
        }
    }
    pub fn close(&self) {
        if !self.over() {
            kill(self.pid, libc::SIGTERM);
        }
        self.wait();
    }
    pub fn log(&self) -> String {
        self.log.lock().unwrap().clone()
    }
    pub fn state(&self) -> Value {
        read_json(&self.home.join("board.json")).unwrap_or_else(fresh_state)
    }
    pub fn cards(&self) -> Vec<Value> {
        self.state()["cards"].as_object().map(|m| m.values().cloned().collect()).unwrap_or_default()
    }
    /// A card or an idea.
    pub fn card(&self, id: &str) -> Value {
        let state = self.state();
        state["cards"].get(id).or(state["ideas"].get(id)).cloned().unwrap_or(Value::Null)
    }
    pub fn spent(&self, id: Option<&str>) -> f64 {
        purse::spent(&self.home, id)
    }
    /// The part of it that is only set aside, for calls that have not said what they cost.
    pub fn held(&self, id: Option<&str>) -> f64 {
        purse::held(&self.home, id)
    }
    /// What is being done now, and all that was done for a card, or for "plan".
    pub fn running(&self) -> Vec<Value> {
        live::running(&self.home)
    }
    pub fn history(&self, id: &str) -> Vec<Value> {
        if id == "plan" || !self.card(id).is_null() { live::history(&self.home, id) } else { Vec::new() }
    }
    pub fn models(&self) -> Value {
        models::models(&self.home).unwrap_or(Value::Null)
    }
    pub fn offers(&self) -> Vec<String> {
        models::offers(&self.agents, models::PORTS)
    }
    /// Another model for a job, from its next call on.
    pub fn give(&self, job: &str, who: &str) -> Res<()> {
        models::choose(&self.home, job, who, &self.agents)
    }
    pub fn idea(&self, text: &str) {
        self.send("ideas", json!({"idea": text}));
    }
    pub fn add(&self, card: Value) {
        self.send("moves", json!({"add": card}));
    }
    pub fn edit(&self, card: Value) {
        self.send("moves", json!({"edit": card}));
    }
    /// What you do with what every card is held to: "add", "edit", "remove" or "project".
    pub fn lesson(&self, what: &str, id: &str, text: &Value) {
        self.send("moves", json!({"lesson": {"do": what, "id": id, "text": text}}));
    }
    pub fn go(&self, id: &str, what: &str) {
        self.go_with(id, what, json!({}));
    }
    pub fn go_with(&self, id: &str, what: &str, mut more: Value) {
        more["move"] = json!(id);
        more["do"] = json!(what);
        self.send("moves", more);
    }

    /// Something the planner suggested, while nobody has decided on it.
    pub fn suggestion(&self, id: &str) -> Option<Value> {
        self.state()["suggestions"].get(id).filter(|i| i["column"] == "Suggested").cloned()
    }
    /// "card" (`more` may have a title, a text and checks), "drop" or "posted" (`more` has its `url`). Waits until the board has it.
    pub fn suggested(&self, id: &str, what: &str, mut more: Value) {
        more["suggestion"] = json!(id);
        more["do"] = json!(what);
        self.send("moves", more);
        for _ in 0..250 {
            if self.over() || self.suggestion(id).is_none() {
                return;
            }
            sleep(20);
        }
    }

    fn desk(&self, method: &str, path: &str, body: Option<&str>) -> Res<(u16, Value)> {
        let (port, token) = &self.desk;
        let headers = [("x-desk-token", token.clone()), ("origin", format!("http://127.0.0.1:{port}"))];
        let (code, text) = http::call(method, *port, path, &headers, body, Some(Duration::from_secs(20)))?;
        Ok((code, serde_json::from_str(&text).unwrap_or(Value::Null)))
    }
    /// Press a button of a question. The answer goes through the engine's desk, as any person's does.
    pub fn choose(&self, id: &str, option: &str) -> Res<()> {
        let turn = self.card(id)["turn"].clone();
        let (_, desk) = self.desk("GET", "/state", None).unwrap_or_default();
        let item = array(&desk, "items").iter().find(|i| i["status"] == "waiting" && i["payload"]["card"]["id"] == id && i["payload"]["card"]["turn"] == turn);
        let item = item.ok_or("nobody is asking about this any more")?;
        let (code, said) = self.desk("POST", "/answer", Some(&json!({"item": item["id"], "kind": "choose", "option": option}).to_string()))?;
        if code == 200 { Ok(()) } else { Err(said["error"].as_str().unwrap_or("refused").into()) }
    }
    /// What a card changes: against the project branch, or, once merged, in its merge.
    pub fn diff(&self, id: &str) -> Res<String> {
        let c = self.card(id);
        let (merged, built) = (s(&c, "commit"), s(&c["task"], "commit"));
        if !merged.is_empty() {
            git(&self.repo, &["diff", &format!("{merged}^1"), merged])
        } else if !built.is_empty() {
            git(&self.repo, &["diff", &format!("{}...{built}", self.branch)])
        } else {
            Ok(String::new())
        }
    }
}
