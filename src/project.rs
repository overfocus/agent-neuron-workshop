//! How a project that is not npm is tested. A person says it once, in `factory.json` at its root (docs/LANGUAGES.md).
//!
//! Commands are words with spaces between them: no quotes, no shell. The file is read from the commit and never from the
//! working copy, and an agent that changes it ends its task: it says what agents may run. Without it, npm is used.
use crate::util::{Res, git};
use regex::Regex;
use serde_json::Value;
use std::path::Path;
use std::sync::LazyLock;

pub const FILE: &str = "factory.json";
const KEYS: [&str; 5] = ["test", "setup", "run", "locked", "page"];
const MOST_PAGES: usize = 6;
/// Also what fits in `Bash(<words>:*)` and cannot say more than that there.
static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_@%+=:./-]+$").unwrap());

/// The project's app, if it has pages to look at: how it is started, where it answers then, and which pages count.
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub start: Vec<String>,
    pub url: String,
    pub port: u16,
    pub look: Vec<String>,
}
fn page_in(said: &Value) -> Res<Page> {
    static URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(http://(?:localhost|127\.0\.0\.1):(\d{1,5}))/?$").unwrap());
    static PATH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^/[^\s\\]*$").unwrap());
    let Some(map) = said.as_object() else { return Err(format!("{FILE}: `page` must be an object")) };
    if let Some(odd) = map.keys().find(|k| !["start", "url", "look"].contains(&k.as_str())) {
        return Err(format!("{FILE}: not known in `page`: {odd}. It may have start, url, look"));
    }
    let url = URL.captures(said["url"].as_str().unwrap_or(""));
    let Some((url, port)) = url.and_then(|u| Some((u[1].to_string(), u[2].parse::<u16>().ok().filter(|p| *p > 0)?))) else {
        return Err(format!("{FILE}: `url` in `page` must be an address on this computer with its port, such as http://localhost:4100. It was: {}", said["url"]));
    };
    let look: Vec<String> = match map.get("look") {
        None => vec!["/".into()],
        Some(Value::Array(a)) if (1..=MOST_PAGES).contains(&a.len()) && a.iter().all(|p| p.as_str().is_some_and(|p| PATH.is_match(p))) => a.iter().map(|p| p.as_str().unwrap().into()).collect(),
        _ => return Err(format!("{FILE}: `look` in `page` must be a list of one to {MOST_PAGES} paths that begin with /")),
    };
    Ok(Page { start: words("start", &said["start"])?, url, port, look })
}

#[derive(Debug, Clone, PartialEq)]
pub struct Project {
    pub test: Vec<String>,
    pub setup: Option<Vec<String>>,
    pub run: Vec<Vec<String>>,
    pub locked: Vec<String>,
}
impl Project {
    pub fn holds(&self, file: &str) -> bool {
        self.locked.iter().any(|p| file == p || file.starts_with(&format!("{p}/")))
    }
}

fn show(cwd: &Path, at: &str, file: &str) -> Res<Option<String>> {
    // The listing first: only a file that is not there may count as none.
    if git(cwd, &["ls-tree", "--full-tree", "--name-only", at, "--", file])?.is_empty() {
        return Ok(None);
    }
    git(cwd, &["show", &format!("{at}:{file}")]).map(Some)
}

fn words(key: &str, said: &Value) -> Res<Vec<String>> {
    let list: Vec<String> = said.as_str().unwrap_or("").split_whitespace().map(String::from).collect();
    if list.is_empty() || !list.iter().all(|w| WORD.is_match(w)) {
        return Err(format!("{FILE}: `{key}` must be a command of plain words, without quotes or shell signs. It was: {said}"));
    }
    Ok(list)
}

/// What `factory.json` says at a commit about tests and commands; none without one, or when it says only `page`: then npm is
/// used. An error if it cannot be used.
pub fn project(cwd: &Path, at: &str) -> Res<Option<Project>> {
    Ok(all(cwd, at)?.0)
}
pub fn page(cwd: &Path, at: &str) -> Res<Option<Page>> {
    Ok(all(cwd, at)?.1)
}
fn all(cwd: &Path, at: &str) -> Res<(Option<Project>, Option<Page>)> {
    let Some(text) = show(cwd, at, FILE)? else { return Ok((None, None)) };
    let said: Value = serde_json::from_str(&text).map_err(|e| format!("{FILE} is not JSON: {e}"))?;
    let Some(map) = said.as_object() else { return Err(format!("{FILE} must be an object")) };
    let odd: Vec<_> = map.keys().filter(|k| !KEYS.contains(&k.as_str())).cloned().collect();
    if !odd.is_empty() {
        return Err(format!("{FILE}: not known: {}. It may have {}", odd.join(", "), KEYS.join(", ")));
    }
    let list = |key: &str| -> Res<Vec<Value>> {
        match map.get(key) {
            None => Ok(Vec::new()),
            Some(Value::Array(a)) if a.iter().all(|x| x.as_str().is_some_and(|x| !x.trim().is_empty())) => Ok(a.clone()),
            _ => Err(format!("{FILE}: `{key}` must be a list of texts")),
        }
    };
    let page = map.get("page").map(page_in).transpose()?;
    if page.is_some() && map.len() == 1 {
        return Ok((None, page));
    }
    let own = Project {
        test: words("test", &said["test"])?,
        setup: map.get("setup").map(|v| words("setup", v)).transpose()?,
        run: list("run")?.iter().map(|r| words("run", r)).collect::<Res<_>>()?,
        locked: list("locked")?
            .iter()
            .map(|p| {
                let p = p.as_str().unwrap_or("").trim();
                p.strip_prefix("./").unwrap_or(p).trim_end_matches('/').to_string()
            })
            .collect(),
    };
    Ok((Some(own), page))
}

/// The command that runs every test of the project, or none if it does not say.
pub fn test_command(cwd: &Path, at: &str) -> Res<Option<Vec<String>>> {
    if let Some(own) = project(cwd, at)? {
        return Ok(Some(own.test));
    }
    let package = show(cwd, at, "package.json")?.and_then(|t| serde_json::from_str::<Value>(&t).ok()).unwrap_or(Value::Null);
    let has = package["scripts"]["test"].as_str().is_some_and(|t| !t.is_empty());
    Ok(has.then(|| vec!["npm".into(), "test".into()]))
}

/// The tools of a stage in this project: where it says its own commands, those stand in for npm and node.
pub fn tools_in(cwd: &Path, tools: &[&str]) -> Res<Vec<String>> {
    let npm = |t: &str| t.starts_with("Bash(npm ") || t.starts_with("Bash(node:");
    let all = tools.iter().map(|t| t.to_string());
    if !tools.iter().any(|t| npm(t)) {
        return Ok(all.collect());
    }
    let Some(own) = project(cwd, "HEAD")? else { return Ok(all.collect()) };
    let mut out: Vec<String> = all.filter(|t| !npm(t)).collect();
    for c in std::iter::once(&own.test).chain(&own.run) {
        let t = format!("Bash({}:*)", c.join(" "));
        if !out.contains(&t) {
            out.push(t)
        }
    }
    Ok(out)
}
