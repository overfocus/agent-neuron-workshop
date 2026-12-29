//! A notification of macOS when something begins to wait for you, so that the page need not be in sight.
use crate::util::{head, s};
use serde_json::Value;
use std::collections::HashSet;
use std::process::{Command, Stdio};

/// What waits for a person and was not told yet, as a heading and a text. A question asked again counts as new.
#[derive(Default)]
pub struct Notices(HashSet<String>);
impl Notices {
    pub fn fresh(&mut self, state: &Value) -> Vec<(String, String)> {
        let all = |what: &str| state[what].as_object().map(|m| m.values().cloned().collect::<Vec<_>>()).unwrap_or_default();
        let mut out = Vec::new();
        for it in all("ideas").iter().chain(&all("cards")) {
            let what = match s(it, "column") {
                "Approve" => "Ready for your yes",
                "Stuck" => "Stuck, and needs you",
                "Asking" => "Has a question for you",
                _ => continue,
            };
            if self.0.insert(format!("{}#{}", s(it, "id"), it["turn"])) {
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
