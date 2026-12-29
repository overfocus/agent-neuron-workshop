//! What is being done now, and what was done: so that a person can see that it works, on what, and what it did before.
//! A step that runs has a file in `live/`, gone when it is over. What it did is a line each in `activity/<card>.jsonl`, which
//! stays. Both are only to look at: nothing is decided on them, and a failure to write one stops no work.
use crate::util::{head, now, read_json, s, save_json, uuid};
use serde_json::{Value, json};
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// How often a sign of life is written down, in milliseconds.
const BEAT_MS: u64 = 3000;
/// What is shown of a history: its end. Bytes.
const SHOWN: u64 = 200_000;

pub struct Live {
    file: PathBuf,
    log: PathBuf,
    step: Mutex<Value>,
    usd: Mutex<Option<f64>>,
}
impl Live {
    /// `who` is a card's id, or "plan".
    pub fn begin(home: &Path, who: &str, job: &str, by: &str, cap: Option<f64>) -> Live {
        let _ = fs::create_dir_all(home.join("live"));
        let _ = fs::create_dir_all(home.join("activity"));
        let id = uuid();
        let step = json!({"id": id, "who": who, "job": job, "by": by, "cap": cap, "pid": std::process::id(), "began": now(), "beat": now(), "doing": ""});
        let l = Live { file: home.join(format!("live/{id}.json")), log: history_of(home, who), step: Mutex::new(step.clone()), usd: Mutex::new(None) };
        let _ = save_json(&l.file, &step);
        l.write("began", by, None);
        l
    }
    fn write(&self, kind: &str, text: &str, full: Option<&str>) {
        let mut line = {
            let step = self.step.lock().unwrap();
            json!({"t": now(), "step": step["id"], "job": step["job"], "kind": kind, "text": text})
        };
        if let Some(full) = full {
            line["full"] = json!(full);
        }
        if kind == "ended" {
            line["usd"] = json!(*self.usd.lock().unwrap());
        }
        // One write each: reviewers work at the same time.
        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&self.log) {
            let _ = f.write_all(format!("{line}\n").as_bytes());
        }
    }
    /// It said something, whatever it was.
    pub fn beat(&self) {
        let mut step = self.step.lock().unwrap();
        if now() - step["beat"].as_u64().unwrap_or(0) >= BEAT_MS {
            step["beat"] = json!(now());
            let _ = save_json(&self.file, &step);
        }
    }
    pub fn failed(&self, why: &str) {
        self.tell(&Told { kind: "failed", text: why.into(), full: None });
    }
    pub fn tell(&self, t: &Told) {
        let text = &t.text;
        self.write(t.kind, text, t.full.as_deref());
        let mut step = self.step.lock().unwrap();
        step["doing"] = json!(text);
        step["beat"] = json!(now());
        let _ = save_json(&self.file, &step);
    }
    pub fn cost(&self, usd: f64) {
        *self.usd.lock().unwrap() = Some(usd);
    }
}
impl Drop for Live {
    fn drop(&mut self) {
        self.write("ended", "", None);
        let _ = fs::remove_file(&self.file);
    }
}

fn history_of(home: &Path, who: &str) -> PathBuf {
    home.join(format!("activity/{who}.jsonl"))
}
/// The steps that run now. One whose program is gone left its file behind, and does not count.
pub fn running(home: &Path) -> Vec<Value> {
    let Ok(dir) = fs::read_dir(home.join("live")) else { return Vec::new() };
    let mut all: Vec<Value> = dir.flatten().filter_map(|e| read_json(&e.path())).filter(|l| l["pid"].as_i64().is_some_and(|p| unsafe { libc::kill(p as i32, 0) } == 0)).collect();
    all.sort_by_key(|l| (l["began"].as_u64(), s(l, "id").to_string()));
    all
}
/// What was done for a card, oldest first. Of a long one, the end.
pub fn history(home: &Path, who: &str) -> Vec<Value> {
    let Ok(mut f) = fs::File::open(history_of(home, who)) else { return Vec::new() };
    let size = f.metadata().map(|m| m.len()).unwrap_or(0);
    let _ = f.seek(SeekFrom::Start(size.saturating_sub(SHOWN)));
    let mut bytes = Vec::new();
    let _ = f.read_to_end(&mut bytes);
    String::from_utf8_lossy(&bytes).lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

/// One thing that an agent did or said.
pub struct Told {
    pub kind: &'static str,
    pub text: String,
    /// The whole command, when the text is only what it is for, or its beginning.
    pub full: Option<String>,
}
/// What a line of Claude Code's stream says that it does, in words.
pub fn told(m: &Value, cwd: &Path) -> Vec<Told> {
    if m["type"] != "assistant" {
        return Vec::new();
    }
    // Everything happens in the card's folder, so its long name says nothing.
    let here = cwd.display().to_string();
    let line = |t: &str| {
        let t = t.split_whitespace().collect::<Vec<_>>().join(" ").replace(&format!("{here}/"), "");
        [";", " &&"].iter().find_map(|end| t.strip_prefix(&format!("cd {here}{end} "))).unwrap_or(&t).to_string()
    };
    let one = |kind, text: String| Some(Told { kind, text: head(&line(&text), 300), full: None });
    crate::util::array(&m["message"], "content")
        .iter()
        .filter_map(|c| match s(c, "type") {
            "text" if !s(c, "text").trim().is_empty() => one("said", s(c, "text").into()),
            "tool_use" => {
                let i = &c["input"];
                match s(c, "name") {
                    "StructuredOutput" => None,
                    "Bash" => {
                        let (command, what) = (line(s(i, "command")), line(s(i, "description")));
                        let short = head(&command, 90);
                        let full = (!what.is_empty() || short != command).then(|| head(&command, 2000));
                        Some(Told { kind: "did", text: if what.is_empty() { format!("Run {short}") } else { head(&what, 160) }, full })
                    }
                    "Read" => one("did", format!("Read {}", s(i, "file_path"))),
                    "Edit" | "Write" | "MultiEdit" => one("did", format!("Change {}", s(i, "file_path"))),
                    "Grep" | "Glob" => one("did", format!("Search for {}", head(s(i, "pattern"), 80))),
                    other => one("did", other.to_string()),
                }
            }
            _ => None,
        })
        .collect()
}
