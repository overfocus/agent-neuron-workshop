//! One question to an agent: a prompt in, JSON of a given shape out. The money is set aside first (purse.rs), then whoever has
//! this job is asked (models.rs) with that as its cap, and then its cost is written down.
//!
//! An agent that is silent for long is stopped. When it stalls or dies on the way, the next try resumes its session and keeps
//! the work done so far. An answer that is an error (over its cap, a failed service) is not tried again: a cap is a cap.
use crate::live::{Live, told};
use crate::models::{self, Agent};
use crate::project::tools_in;
use crate::purse::{self, Want, settle, take};
use crate::util::{Res, Stop, array, head, kill, missing, read_json, s, uuid};
use regex::Regex;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

const TRIES: usize = 2;
const STOP_MS: u64 = 1500;
const CONTINUE: &str = "An earlier try of this task was interrupted. This session holds what it did, so go on from there and do not redo finished work. The task again:\n\n";
/// The agents may write files and not delete them, and Claude Code does not tell them.
const RULE: &str = "You can create and change files here, but the permissions do not let you delete, move or rename one. So never make a temporary file in this project, not even to try something: any file that is left uncommitted makes your work unusable. If the task needs a file of the project deleted, list it in `delete` if your answer has that, and otherwise say so.";

pub const READ: &[&str] = &["Read", "Grep", "Glob", "Bash(git log:*)", "Bash(git diff:*)", "Bash(git show:*)", "Bash(git status:*)", "Bash(ls:*)"];
pub const CHECK: &[&str] = &["Read", "Grep", "Glob", "Bash(git diff:*)", "Bash(git status:*)", "Bash(npm test:*)", "Bash(npm run:*)", "Bash(node:*)", "Bash(ls:*)"];
pub const WRITE: &[&str] = &[
    "Read",
    "Grep",
    "Glob",
    "Edit",
    "Write",
    "Bash(git diff:*)",
    "Bash(git status:*)",
    "Bash(git add:*)",
    "Bash(git commit:*)",
    "Bash(npm test:*)",
    "Bash(npm run:*)",
    "Bash(npm install:*)",
    "Bash(npm uninstall:*)",
    "Bash(npm ci:*)",
    "Bash(node:*)",
    "Bash(ls:*)",
    "Bash(mkdir:*)",
];

/// What every neuron is told, in WORKSHOP.
#[derive(Clone)]
pub struct Shop {
    pub repo: PathBuf,
    pub home: PathBuf,
    pub branch: String,
    pub tries: i64,
    pub limit: f64,
    /// How Claude Code is started: its words, of which the first is a program.
    pub claude: Vec<String>,
    /// Dollars for everything together; without it only the cards have a limit.
    pub total: Option<f64>,
    /// The file with agents of yours.
    pub agents: PathBuf,
}
impl Shop {
    pub fn to_json(&self) -> Value {
        json!({"repo": self.repo, "home": self.home, "branch": self.branch, "tries": self.tries, "limit": self.limit, "claude": self.claude, "total": self.total, "agents": self.agents})
    }
    pub fn from_env() -> Res<Shop> {
        let v: Value = std::env::var("WORKSHOP").ok().and_then(|t| serde_json::from_str(&t).ok()).ok_or("WORKSHOP is not set: this is started by the workshop")?;
        Ok(Shop {
            repo: s(&v, "repo").into(),
            home: s(&v, "home").into(),
            branch: s(&v, "branch").into(),
            tries: v["tries"].as_i64().unwrap_or(3),
            limit: v["limit"].as_f64().unwrap_or(3.0),
            claude: crate::util::texts(&v, "claude"),
            total: v["total"].as_f64(),
            agents: s(&v, "agents").into(),
        })
    }
}

pub struct Ask<'a> {
    /// plan, tests, build, verify or review.
    pub job: &'a str,
    pub prompt: String,
    pub schema: Value,
    /// For a reviewer: it gets the change as text and nothing to act with.
    pub system: Option<&'a str>,
    pub tools: &'a [&'a str],
    pub effort: &'a str,
    pub stall_ms: u64,
    pub cwd: PathBuf,
    /// A folder outside `cwd` that it may read too: the pictures of a page.
    pub also: Option<PathBuf>,
    /// A session to go on from, as a fork, and what it had cost.
    pub resume: Option<(String, f64)>,
}
#[derive(Debug, Clone)]
pub struct Answer {
    pub value: Value,
    pub session: String,
    /// What this call cost, and what the agent says its session has.
    pub usd: f64,
    pub total: f64,
    /// Why a try before it was lost, if one was.
    pub retried: Option<String>,
}
struct Fail {
    why: String,
    /// It stalled or died on the way, with no answer.
    lost: bool,
}
fn fail<T>(why: impl Into<String>) -> Result<T, Fail> {
    Err(Fail { why: why.into(), lost: false })
}

pub fn object(properties: Value) -> Value {
    let required: Vec<&String> = properties.as_object().map(|m| m.keys().collect()).unwrap_or_default();
    json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false})
}

/// Whether Claude Code has a transcript of the session: it refuses a new one that exists, and to resume one that does not.
fn started(id: &str) -> bool {
    let config = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|c| !c.is_empty()).map(PathBuf::from).unwrap_or_else(|| crate::home::user().join(".claude"));
    std::fs::read_dir(config.join("projects")).is_ok_and(|dir| dir.flatten().any(|d| d.path().join(format!("{id}.jsonl")).exists()))
}

pub fn ask(shop: &Shop, a: &Ask, stop: &Stop) -> Res<Answer> {
    let id = uuid();
    let mut lost: Vec<String> = Vec::new();
    loop {
        let again = !lost.is_empty() && started(&id);
        match once(shop, a, &id, again, stop) {
            Ok(mut answer) => {
                answer.retried = (!lost.is_empty()).then(|| lost.join("; "));
                return Ok(answer);
            }
            Err(e) => {
                let why = format!("{}: {}", a.job, e.why);
                if !e.lost || lost.len() + 1 >= TRIES || a.system.is_some() || stop.is() {
                    return Err(if e.lost && started(&id) { format!("{why} (session {id})") } else { why });
                }
                eprintln!("{why}: trying again in session {id}");
                lost.push(why);
            }
        }
    }
}

fn once(shop: &Shop, a: &Ask, id: &str, again: bool, stop: &Stop) -> Result<Answer, Fail> {
    let to = |why: String| Fail { why, lost: false };
    let home = &shop.home;
    let who = models::models(home).map_err(to)?[a.job].clone();
    let Some(cap) = who["usd"].as_f64() else { return fail(format!("caps.json has no cap for \"{}\", so it is not asked", a.job)) };
    let mind = models::agent(s(&who, "who"), &shop.agents).map_err(to)?;
    // One card is worked on at a time, so the board says whose call this is.
    let board = read_json(&home.join("board.json")).unwrap_or(Value::Null);
    let card = board["cards"].as_object().into_iter().flat_map(|m| m.values()).find(|c| ["Building", "Review"].contains(&s(c, "column")));
    let (on, limit) = match (a.job, card) {
        ("plan", _) => ("plan", None),
        (_, Some(c)) => (s(c, "id"), c["limit"].as_f64()),
        _ => return fail("no card is being worked on"),
    };
    let (call, cap) = take(home, &Want { who: on, job: a.job, by: &mind.by, cap, limit, total: shop.total, free: mind.free }).map_err(to)?;
    let live = Live::begin(home, on, a.job, s(&who, "who"), (!mind.free).then_some(cap));
    let answer = paid(shop, a, id, again, stop, &mind, (&call, cap), &live);
    if let Err(e) = &answer {
        live.failed(&e.why);
    }
    answer
}
/// The call itself, with its money set aside.
#[allow(clippy::too_many_arguments)]
fn paid(shop: &Shop, a: &Ask, id: &str, again: bool, stop: &Stop, mind: &Agent, (call, cap): (&str, f64), live: &Live) -> Result<Answer, Fail> {
    let to = |why: String| Fail { why, lost: false };
    let home = &shop.home;

    let prompt = if again { format!("{CONTINUE}{}", a.prompt) } else { a.prompt.clone() };
    // What is resumed: the try that was lost, or the session of an earlier step, as a fork.
    let resumed = if again { Some((id.to_string(), 0.0)) } else { a.resume.clone() };
    let before = resumed.as_ref().and_then(|(r, _)| purse::session(home, r));
    let (value, total) = match &mind.command {
        Some(command) => {
            let (value, usd) = own(a, mind, command, &prompt, cap, stop, live)?;
            // As Claude Code does, a resumed session reports what came before it too.
            (value, before.as_ref().and_then(|b| b["total"].as_f64()).unwrap_or(0.0) + usd)
        }
        None => {
            // Another agent's session means nothing here. The task says all that is needed.
            let theirs = before.as_ref().is_some_and(|b| s(b, "by") != mind.by);
            let session = if again {
                vec!["--resume".to_string(), id.into()]
            } else {
                let mut v = match &resumed {
                    Some((r, _)) if !theirs => vec!["--resume".into(), r.clone(), "--fork-session".into()],
                    _ => vec![],
                };
                v.extend(["--session-id".into(), id.into()]);
                v
            };
            let r = code(shop, a, mind, &prompt, cap, session, stop, live)?;
            let cost = r["total_cost_usd"].as_f64();
            // Without a result nobody knows what it cost, so it stays at its cap. A free model costs nothing, whatever is said.
            if let Some(total) = cost {
                let resumed = resumed.as_ref().filter(|_| !theirs).map(|(r, _)| r.as_str());
                settle(home, call, if mind.free { 0.0 } else { total }, r["session_id"].as_str().unwrap_or(id), resumed).map_err(to)?;
                live.cost(purse::cost(home, call));
            }
            if r["is_error"] == true || !r["structured_output"].is_object() {
                let said = r["result"].as_str().filter(|t| !t.is_empty()).unwrap_or("no answer in the shape that was asked for");
                return fail(format!("{}: {}", r["subtype"].as_str().unwrap_or("error"), head(said, 300)));
            }
            let total = if mind.free { 0.0 } else { cost.unwrap_or(0.0) };
            let had = a.resume.as_ref().filter(|_| !theirs).map_or(0.0, |r| r.1);
            return Ok(Answer { value: r["structured_output"].clone(), session: id.into(), usd: (total - had).max(0.0), total, retried: None });
        }
    };
    settle(home, call, total, id, resumed.as_ref().map(|(r, _)| r.as_str())).map_err(to)?;
    live.cost(purse::cost(home, call));
    let had = a.resume.as_ref().map_or(0.0, |r| r.1);
    Ok(Answer { value, session: id.into(), usd: (total - had).max(0.0), total, retried: None })
}

/// Its lines as they come, and what it wrote to standard error.
struct Running {
    child: Child,
    lines: Receiver<Option<String>>,
    err: Arc<Mutex<String>>,
}
fn start(mut command: Command, input: Option<String>) -> Result<Running, Fail> {
    let bin = command.get_program().to_string_lossy().into_owned();
    // In this neuron's process group on purpose: what the engine kills with it, the agent is killed with it.
    let mut child =
        command.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| Fail { why: missing(&bin, &e), lost: false })?;
    if let (Some(text), Some(mut pipe)) = (input, child.stdin.take()) {
        std::thread::spawn(move || pipe.write_all(text.as_bytes()));
    }
    let (send, lines) = channel();
    let alive = send.clone();
    let out = child.stdout.take().unwrap();
    std::thread::spawn(move || {
        let mut out = BufReader::new(out);
        let mut buf = Vec::new();
        while matches!(out.read_until(b'\n', &mut buf), Ok(1..)) {
            if send.send(Some(String::from_utf8_lossy(&buf).into_owned())).is_err() {
                break;
            }
            buf.clear();
        }
    });
    let err: Arc<Mutex<String>> = Arc::default();
    let (mut pipe, kept) = (child.stderr.take().unwrap(), err.clone());
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n @ 1..) = pipe.read(&mut buf) {
            let mut e = kept.lock().unwrap();
            e.push_str(&String::from_utf8_lossy(&buf[..n]));
            let count = e.chars().count();
            if count > 2000 {
                *e = e.chars().skip(count - 2000).collect();
            }
            drop(e);
            let _ = alive.send(None); // it said nothing for us, and it lives
        }
    });
    Ok(Running { child, lines, err })
}
impl Running {
    /// Hands on each line until it is over. The error is why it was stopped.
    fn follow(&mut self, stall: Duration, stop: &Stop, mut each: impl FnMut(String)) -> Result<Option<i32>, Fail> {
        let mut last = Instant::now();
        loop {
            match self.lines.recv_timeout(Duration::from_millis(50)) {
                Ok(l) => {
                    last = Instant::now();
                    if let Some(l) = l {
                        each(l)
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {}
            }
            let why = if stop.is() {
                "stopped".to_string()
            } else if last.elapsed() > stall {
                format!("stalled: no output for {} s", stall.as_secs())
            } else {
                continue;
            };
            kill(self.child.id() as i32, libc::SIGTERM);
            let hard = Instant::now() + Duration::from_millis(STOP_MS);
            while let Ok(None) = self.child.try_wait() {
                if Instant::now() > hard {
                    let _ = self.child.kill();
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            while let Ok(l) = self.lines.try_recv() {
                if let Some(l) = l {
                    each(l) // what it said before it went may be the result, with the cost
                }
            }
            return Err(Fail { why, lost: !stop.is() });
        }
        self.child.wait().map(|s| s.code()).map_err(|e| Fail { why: e.to_string(), lost: true })
    }
}

#[allow(clippy::too_many_arguments)]
/// Claude Code, on your account or with another service's model behind it. The answer is its `result` line.
fn code(shop: &Shop, a: &Ask, mind: &Agent, prompt: &str, cap: f64, session: Vec<String>, stop: &Stop, live: &Live) -> Result<Value, Fail> {
    let cap = if mind.free { "100".into() } else { cap.to_string() };
    let schema = a.schema.to_string();
    let mut c = Command::new(shop.claude.first().map(String::as_str).unwrap_or("claude"));
    c.args(shop.claude.iter().skip(1)).current_dir(&a.cwd).env_remove("WORKSHOP");
    let mut input = None;
    if let Some(system) = a.system {
        c.args([
            "-p",
            "--system-prompt",
            system,
            "--json-schema",
            &schema,
            "--output-format",
            "json",
            "--tools",
            "",
            "--setting-sources",
            "",
            "--strict-mcp-config",
            "--safe-mode",
            "--no-session-persistence",
        ]);
        input = Some(prompt.to_string());
    } else {
        // Partial messages too, so a long answer or thought is not taken for silence.
        c.args([
            "-p",
            prompt,
            "--effort",
            a.effort,
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
            "--json-schema",
            &schema,
            "--permission-mode",
            "dontAsk",
            "--allowedTools",
        ]);
        c.args(tools_in(&a.cwd, a.tools).map_err(|why| Fail { why, lost: false })?);
        if a.tools == READ {
            c.args(read_only());
        }
        c.args(session);
        if let Some(also) = &a.also {
            c.arg("--add-dir").arg(also);
        }
        if a.tools == WRITE {
            c.args(["--append-system-prompt", RULE]);
        }
    }
    c.args(["--max-budget-usd", &cap, "--model", &mind.model]);
    if !mind.env.is_empty() {
        // Claude Code asks a small model for small things: with another service behind it, that is the same one.
        c.env("ANTHROPIC_DEFAULT_HAIKU_MODEL", &mind.model).envs(mind.env.iter().map(|(k, v)| (k, v)));
    }
    let mut running = start(c, input)?;
    let (mut begun, mut result) = (false, None);
    let ended = running.follow(Duration::from_millis(a.stall_ms), stop, |l| {
        live.beat();
        if let Ok(m) = serde_json::from_str::<Value>(&l) {
            begun = true;
            for t in told(&m, &a.cwd) {
                live.tell(&t);
            }
            if m["type"] == "result" {
                result = Some(m); // the last one: a late message can start another turn after one
            }
        }
    });
    match (result, ended) {
        (Some(r), _) => Ok(r),
        (None, Err(e)) => Err(e),
        // One that never began (not signed in, a bad flag) would only fail the same way again.
        (None, Ok(exit)) => {
            Err(Fail { why: format!("claude exited {} with no result: {}", exit.map_or("by a signal".into(), |e| e.to_string()), head(running.err.lock().unwrap().trim(), 300)), lost: begun })
        }
    }
}

/// Any program: the job as JSON on its standard input, `{ "answer": …, "usd": 0.12 }` on its standard output.
fn own(a: &Ask, mind: &Agent, command: &[String], prompt: &str, cap: f64, stop: &Stop, live: &Live) -> Result<(Value, f64), Fail> {
    let writes = a.tools == WRITE;
    let system: Vec<&str> = a.system.into_iter().chain(writes.then_some(RULE)).collect();
    let input = json!({"job": a.job, "model": mind.model, "system": system.join("\n\n"), "prompt": prompt, "schema": a.schema, "writes": writes, "usd": cap}).to_string();
    let mut c = Command::new(&command[0]);
    c.args(&command[1..]).current_dir(&a.cwd).env_remove("WORKSHOP").envs(mind.env.iter().map(|(k, v)| (k, v)));
    let mut running = start(c, Some(input)).map_err(|e| Fail { why: format!("{}: {}", mind.by, e.why), ..e })?;
    let mut out = String::new();
    let exit = running.follow(Duration::from_millis(a.stall_ms), stop, |l| {
        live.beat();
        out += &l
    })?;
    let said: Value = serde_json::from_str(&out).unwrap_or(Value::Null);
    if exit != Some(0) {
        let err = running.err.lock().unwrap().trim().to_string();
        let skip = err.chars().count().saturating_sub(300);
        return fail(format!("{}: it ended with {}: {}", mind.by, exit.map_or("a signal".into(), |e| e.to_string()), err.chars().skip(skip).collect::<String>()));
    }
    if !said["answer"].is_object() {
        return fail(format!("{}: it did not print {{\"answer\": …}}", mind.by));
    }
    // One that does not say what it cost counts as its cap.
    let usd = if mind.free { 0.0 } else { said["usd"].as_f64().filter(|n| *n >= 0.0).unwrap_or(cap) };
    Ok((said["answer"].clone(), usd))
}

/// What holds a step that only reads to reading, whatever the project's or your own settings allow: no other tool, no MCP
/// server, and every shell command looked at first by this program.
fn read_only() -> Vec<String> {
    let starts: Vec<&str> = READ.iter().filter_map(|t| t.strip_prefix("Bash(")?.strip_suffix(":*)")).collect();
    let quote = |s: &str| format!("'{}'", s.replace('\'', "'\\''"));
    let command = [quote(&crate::home::exe().to_string_lossy()), "read-only".into(), quote(&json!(starts).to_string())].join(" ");
    let settings = json!({"hooks": {"PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": command, "onFailure": "block"}]}]}});
    ["--tools", "Read,Grep,Glob,Bash", "--strict-mcp-config", "--settings", &settings.to_string()].map(String::from).to_vec()
}

static QUOTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"'[^']*'|"[^"]*""#).unwrap());
static OUTPUT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^--ou(t(p(ut?)?)?)?(=|$)").unwrap());
/// Why a shell command is refused, or none if it may run: `git diff --output=<file>` begins as an allowed one does, and
/// writes a file. One plain command passes; anything the shell would expand, chain or redirect does not.
pub fn refusal(command: &str, starts: &[String]) -> Option<String> {
    let text = command.trim();
    let bare = QUOTED.replace_all(text, "q");
    let doubled: String = QUOTED.find_iter(text).map(|q| q.as_str()).filter(|q| q.starts_with('"')).collect();
    if bare.contains(|c| ";&|<>`$\\{}*?[]()\r\n'\"".contains(c)) || doubled.contains(['`', '$', '\\']) {
        return Some("one plain command at a time: no pipes, redirects, chains, variables or unquoted wildcards".into());
    }
    let joined = QUOTED.replace_all(text, |q: &regex::Captures| q[0][1..q[0].len() - 1].split_whitespace().collect::<Vec<_>>().join("_"));
    let words: Vec<&str> = joined.split_whitespace().collect();
    if !starts.iter().any(|s| s.split(' ').enumerate().all(|(i, w)| words.get(i) == Some(&w))) {
        return Some(format!("only these: {}", starts.join(", ")));
    }
    // Any shortening of --output too, in case a git takes one.
    words.iter().any(|w| OUTPUT.is_match(w)).then(|| "--output writes a file".into())
}
/// `neuron-workshop read-only <starts>`: Claude Code gives the call on standard input, and exit code 2 refuses it.
pub fn guard(starts: &str) -> i32 {
    let mut input = String::new();
    let read = std::io::stdin().read_to_string(&mut input).is_ok();
    let call: Value = serde_json::from_str(&input).unwrap_or(Value::Null);
    let starts: Value = serde_json::from_str(starts).unwrap_or(Value::Null);
    let starts: Vec<String> = array(&json!({"s": starts}), "s").iter().filter_map(|x| x.as_str().map(String::from)).collect();
    let why = match call["tool_input"]["command"].as_str() {
        Some(c) if read && !starts.is_empty() => refusal(c, &starts),
        _ => Some("the command could not be read".into()),
    };
    if let Some(why) = &why {
        eprintln!("This stage is read-only: {why}.");
    }
    if why.is_some() { 2 } else { 0 }
}

/// The folder a reviewer is asked in: an empty one, gone afterwards.
pub struct Empty(pub PathBuf);
impl Empty {
    pub fn new() -> Res<Empty> {
        let dir = std::env::temp_dir().join(format!("workshop-reviewer-{}", uuid()));
        std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
        Ok(Empty(dir))
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for Empty {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
