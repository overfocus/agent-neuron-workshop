//! The observer. A neuron that fails tells no other neuron, so this reads the live stream, and what went wrong with a call is
//! handed to the board.
use crate::util::s;
use serde_json::{Value, json};
use std::collections::HashMap;

fn work(neuron: &str) -> &str {
    match neuron {
        "bench" | "build" => "Building",
        "review" => "Review",
        "land" => "Landing",
        "plan" => "Planning",
        _ => "",
    }
}
pub fn lost(about: &Value, code: &str, neuron: &str, message: Option<&str>) -> Value {
    json!({"lost": {"id": about["id"], "turn": about["turn"]}, "code": code, "neuron": neuron, "message": message})
}

#[derive(Default)]
pub struct Watch {
    /// The id of a question's signal, and what it is about.
    asked: HashMap<String, Value>,
    /// What last failed inside a network: out here the engine says only that something did.
    why: HashMap<String, String>,
}
impl Watch {
    /// An event of the run. The answer is for the board, if a call went wrong.
    pub fn seen(&mut self, e: &Value, state: impl Fn() -> Value) -> Option<Value> {
        let at = e["neuron"].as_str().or(e["from"].as_str()).unwrap_or("");
        let kind = s(e, "type");
        let card = Some(&e["payload"]).filter(|p| p["type"] == "json").map(|p| &p["data"]["card"]).filter(|c| c.is_object());
        if let Some(c) = card.filter(|_| kind == "signal" && e["from"] == "board") {
            self.asked.insert(e["id"].to_string(), json!({"id": c["id"], "turn": c["turn"]}));
        }
        let dropped = kind == "drop" && ["hops", "expired"].contains(&s(e, "reason"));
        let quiet = kind == "quiet" && at != "board" && at != "stop";
        if !(dropped || quiet || kind == "error" || kind == "unknown") {
            return None;
        }
        // A task can be too long for the stream to show whole. One is worked on at a time, so its column names it.
        let working = || {
            let state = state();
            let mut all = ["cards", "ideas"].iter().flat_map(|w| state[w].as_object().into_iter().flat_map(|m| m.values()));
            all.find(|c| s(c, "column") == work(at) && !work(at).is_empty()).cloned()
        };
        let about = card.cloned().or_else(|| self.asked.get(&e["replyTo"].to_string()).cloned()).or_else(working)?;
        if dropped {
            return Some(lost(&about, s(e, "reason"), at, None));
        }
        if quiet {
            return Some(lost(&about, "quiet", at, None));
        }
        let code = s(e, "code");
        let inner = self.why.get(at).filter(|_| code == "inner").map(String::as_str);
        Some(lost(&about, code, at, inner.or(e["message"].as_str())))
    }
    /// An event inside one of the networks in it.
    pub fn inside(&mut self, e: &Value) {
        if ["error", "unknown"].contains(&s(e, "type")) {
            self.why.insert(s(e, "instance").into(), format!("{}: {}", s(e, "neuron"), s(e, "message")));
        }
    }
}
