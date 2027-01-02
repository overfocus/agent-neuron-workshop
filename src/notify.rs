//! You are told when something begins to wait for you, so that the page need not be in sight: through a neuron file of
//! yours, which the engine calls for each question (docs/NOTIFY.md), and without one by a notification of macOS.
use crate::util::{head, s};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// The file that says how you are told, if you have written one.
pub fn file() -> Option<PathBuf> {
    Some(crate::home::root().join("notify.neuron.json")).filter(|f| f.exists())
}

/// What waits for a person and was not told yet, as a heading and a text. A question asked again counts as new.
#[derive(Default)]
pub struct Notices(HashSet<String>);
impl Notices {
    /// With `asks` false only what the engine does not ask you, since your own file is told of the rest.
    pub fn fresh(&mut self, state: &Value, asks: bool) -> Vec<(String, String)> {
        let all = |what: &str| state[what].as_object().map(|m| m.values().cloned().collect::<Vec<_>>()).unwrap_or_default();
        let mut out = Vec::new();
        for it in all("ideas").iter().chain(&all("cards")) {
            let what = match s(it, "column") {
                "Approve" | "Stuck" | "Asking" if !asks => continue,
                "Approve" => "Ready for your yes",
                "Stuck" => "Stuck, and needs you",
                "Asking" => "Has a question for you",
                // Once: it may go back to the backlog later.
                "Backlog" if it["ci"].is_string() => "Checks failed on GitHub",
                _ => continue,
            };
            let turn = if what.starts_with("Checks") { json!("ci") } else { it["turn"].clone() };
            if self.0.insert(format!("{}#{turn}", s(it, "id"))) {
                out.push((what.to_string(), format!("{} ({})", head(s(it, "title"), 120), s(it, "id"))));
            }
        }
        out
    }
}

/// The words are given beside the script and not in it, so nothing in a title is run.
pub fn show(project: &str, (heading, text): &(String, String)) {
    if cfg!(target_os = "macos") {
        let script = ["on run a", "display notification (item 3 of a) with title (item 1 of a) subtitle (item 2 of a) sound name \"Glass\"", "end run"];
        let mut c = Command::new("/usr/bin/osascript");
        for l in script {
            c.args(["-e", l]);
        }
        let done = c.args(["--", &format!("Workshop: {project}"), heading, text]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
        if let Ok(mut child) = done {
            std::thread::spawn(move || child.wait());
        }
    }
}
