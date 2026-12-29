//! Who does which job. Each job has a model, and a cap in dollars from caps.json. A project can choose others, while its
//! workshop is open too: every call looks here first, so a choice counts from the next call on.
//!
//!   opus, sonnet, claude-…     a model of Claude Code, on your account (claude:… if its name has a colon in it)
//!   ollama:qwen3-coder         an agent and its model. `ollama` is built in: Claude Code's tools, with a model on this computer
//!   mine:some-model            an agent of yours, from agents.json (docs/MODELS.md)
use crate::http;
use crate::util::{Res, s, save};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

static CAPS: LazyLock<Map<String, Value>> = LazyLock::new(|| serde_json::from_str(include_str!("caps.json")).expect("caps.json is ours"));
pub const PORTS: (u16, u16) = (11434, 1234);

pub fn agents_file() -> PathBuf {
    crate::home::root().join("agents.json")
}

/// Claude Code with another service behind it, as each of them documents it.
fn built_in() -> Map<String, Value> {
    let local = |port: u16, key: &str| json!({"env": {"ANTHROPIC_BASE_URL": format!("http://127.0.0.1:{port}"), "ANTHROPIC_AUTH_TOKEN": key, "ANTHROPIC_API_KEY": ""}, "free": true});
    let mut studio = local(PORTS.1, "lmstudio");
    studio["env"]["CLAUDE_CODE_ATTRIBUTION_HEADER"] = json!("0");
    let all = json!({
        "claude": {"env": {}},
        "ollama": local(PORTS.0, "ollama"),
        "lmstudio": studio,
        "openrouter": {"env": {"ANTHROPIC_BASE_URL": "https://openrouter.ai/api", "ANTHROPIC_API_KEY": ""}, "needsKey": true},
    });
    all.as_object().unwrap().clone()
}

fn read(file: &Path) -> Res<Map<String, Value>> {
    match std::fs::read_to_string(file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Map::new()),
        Err(e) => Err(format!("{}: {e}", file.display())),
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{} is not JSON: {e}", file.display())),
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Agent {
    pub by: String,
    pub model: String,
    pub env: Vec<(String, String)>,
    pub command: Option<Vec<String>>,
    pub free: bool,
}

/// What a name such as "ollama:qwen3" stands for.
pub fn agent(who: &str, file: &Path) -> Res<Agent> {
    let plain = |c: char| !c.is_whitespace() && !c.is_control();
    if who.is_empty() || who.starts_with('-') || who.chars().count() > 200 || !who.chars().all(plain) {
        return Err("that is not the name of a model".into());
    }
    let Some((by, model)) = who.split_once(':') else { return Ok(Agent { by: "claude".into(), model: who.into(), ..Agent::default() }) };
    let mut known = built_in();
    for (name, theirs) in read(file)? {
        // One that is built in needs only what is missing, such as a key.
        let mut a = known.get(&name).cloned().unwrap_or_else(|| json!({}));
        for (k, v) in theirs.as_object().cloned().unwrap_or_default() {
            a[k] = v;
        }
        known.insert(name, a);
    }
    let at = file.display();
    let Some(a) = known.get(by) else { return Err(format!("there is no agent \"{by}\". There is: {}. Others go in {at}", known.keys().cloned().collect::<Vec<_>>().join(", "))) };
    if model.is_empty() {
        return Err(format!("say which model of {by}, as in {by}:some-model"));
    }
    let command = match a.get("command") {
        None | Some(Value::Null) => None,
        Some(Value::Array(w)) if !w.is_empty() && w.iter().all(Value::is_string) => Some(w.iter().map(|w| w.as_str().unwrap().to_string()).collect()),
        _ => return Err(format!("\"command\" of {by} in {at} is not a list of words")),
    };
    if command.is_none() && !a["env"].is_object() {
        return Err(format!("{by} in {at} needs \"command\" or \"env\""));
    }
    let mut env: Vec<(String, String)> = a["env"].as_object().into_iter().flatten().map(|(k, v)| (k.clone(), v.as_str().map_or_else(|| v.to_string(), String::from))).collect();
    let key = s(a, "key");
    if !key.is_empty() {
        env.retain(|(k, _)| k != "ANTHROPIC_AUTH_TOKEN");
        env.push(("ANTHROPIC_AUTH_TOKEN".into(), key.into()));
    } else if a["needsKey"] == true && !env.iter().any(|(k, v)| k == "ANTHROPIC_AUTH_TOKEN" && !v.is_empty()) {
        return Err(format!("{by} needs a key. Put {{\"{by}\": {{\"key\": \"…\"}}}} in {at}"));
    }
    Ok(Agent { by: by.into(), model: model.into(), env, command, free: a["free"] == true })
}

/// Names to choose from. Any other is as good: this only saves typing. An agent of yours can list some, as "models", and what
/// Ollama and LM Studio have on this computer is asked of them.
pub fn offers(file: &Path, ports: (u16, u16)) -> Vec<String> {
    let ask = |by: &str, port: u16, path: &str, list: &str, name: &str| -> Vec<String> {
        let Ok((200, text)) = http::call("GET", port, path, &[], None, Some(Duration::from_secs(1))) else { return Vec::new() };
        let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        v[list].as_array().into_iter().flatten().map(|m| format!("{by}:{}", s(m, name))).collect()
    };
    let mut all: Vec<String> = ["haiku", "sonnet", "opus"].map(String::from).to_vec();
    for (by, a) in read(file).unwrap_or_default() {
        all.extend(a["models"].as_array().into_iter().flatten().filter_map(|m| m.as_str()).map(|m| format!("{by}:{m}")));
    }
    all.extend(ask("ollama", ports.0, "/api/tags", "models", "name"));
    all.extend(ask("lmstudio", ports.1, "/v1/models", "data", "id"));
    all.retain(|w| agent(w, file).is_ok());
    all
}

/// Who does each job in this project, and the cap of one call: { job: { who, usd } }.
pub fn models(home: &Path) -> Res<Value> {
    let own = read(&home.join("models.json"))?;
    Ok(Value::Object(CAPS.iter().map(|(job, c)| (job.clone(), json!({"who": own.get(job).unwrap_or(&c["model"]), "usd": c["usd"]}))).collect()))
}

/// Gives a job to another model; without a name, back to the one it came with.
pub fn choose(home: &Path, job: &str, who: &str, file: &Path) -> Res<()> {
    if !CAPS.contains_key(job) {
        return Err(format!("there is no job \"{job}\". There is: {}", CAPS.keys().cloned().collect::<Vec<_>>().join(", ")));
    }
    let path = home.join("models.json");
    let mut own = read(&path)?;
    if who.is_empty() {
        own.shift_remove(job);
    } else {
        agent(who, file)?;
        own.insert(job.into(), json!(who));
    }
    save(&path, &format!("{}\n", serde_json::to_string_pretty(&own).unwrap()))
}
