//! The level 1 protocol (agent-neuron SPEC 3.2): each signal is answered with what the neuron says, `{payload, to?, replaces?}`,
//! or with nothing. When the engine cancels a call or goes away, its `Stop` is set. A cancelled call is answered only once
//! its work is over, so the engine does not take the place for free while an agent is still spending.
use crate::util::{Res, Stop};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::sync::{Arc, Mutex};

pub struct Call {
    pub payload: Value,
    pub inputs: Vec<Value>,
    /// Whom each input is from; empty for a signal that came from outside or alone.
    pub from: Vec<String>,
    pub stop: Stop,
}

pub fn say(m: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{m}").and_then(|_| out.flush());
}

pub fn reply(re: &Value, said: Res<Option<Value>>) -> Value {
    match said {
        Ok(Some(mut answer)) => {
            answer["type"] = json!("answer");
            answer["re"] = re.clone();
            answer
        }
        Ok(None) => json!({"type": "quiet", "re": re}),
        Err(why) => json!({"type": "error", "re": re, "message": why}),
    }
}

/// Reads the engine's lines until it is gone. `most` is how many calls may be open at once.
pub fn lines(most: u64, mut signal: impl FnMut(Value), mut cancel: impl FnMut(&Value)) {
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Ok(m) = serde_json::from_str::<Value>(&line) else { continue };
        match m["type"].as_str() {
            Some("hello") => say(&json!({"v": 1, "type": "ready", "maxInflight": most})),
            Some("ping") => say(&json!({"type": "pong", "n": m["n"]})),
            Some("cancel") => cancel(&m["re"]),
            Some("signal") => signal(m),
            _ => {}
        }
    }
}

pub fn serve(neuron: impl Fn(Call) -> Res<Option<Value>> + Send + Sync + 'static) {
    let neuron = Arc::new(neuron);
    let open: Arc<Mutex<HashMap<String, Stop>>> = Arc::default();
    let mut threads = Vec::new();
    lines(
        8,
        |mut m| {
            let (re, stop) = (m["re"].clone(), Stop::default());
            open.lock().unwrap().insert(re.to_string(), stop.clone());
            let (neuron, open) = (neuron.clone(), open.clone());
            threads.push(std::thread::spawn(move || {
                let list = |v: Value| if let Value::Array(a) = v { a } else { Vec::new() };
                let call = Call {
                    payload: m["payload"].take(),
                    inputs: list(m["inputs"].take()),
                    from: list(m["from"].take()).iter().map(|f| f.as_str().unwrap_or("").to_string()).collect(),
                    stop: stop.clone(),
                };
                let said = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| neuron(call))).unwrap_or_else(|_| Err("it broke: see its log".into()));
                open.lock().unwrap().remove(&re.to_string());
                say(&if stop.is() { json!({"type": "quiet", "re": re}) } else { reply(&re, said) });
            }));
        },
        |re| {
            if let Some(stop) = open.lock().unwrap().get(&re.to_string()) {
                stop.set()
            }
        },
    );
    for stop in open.lock().unwrap().values() {
        stop.set()
    }
    for t in threads {
        let _ = t.join();
    }
}
