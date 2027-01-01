//! The test lock. One step writes the tests, another writes the code, and the one that writes the code may not touch what
//! judges it. No model decides here. Locked are the files the tests step changed, every test the project already had, the npm
//! script the command goes through, and `factory.json` with what it lists. Adding a test is allowed.
use crate::hold;
use crate::project::{FILE, project};
use crate::util::{Res, Stop, array, git, paths, run, s, texts};
use regex::Regex;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::LazyLock;

pub static TEST_FILE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(^|/)(tests?|__tests__|__snapshots__|specs?|e2e)/|[._-](test|spec)\.[^/]+$|(^|/)test_[^/]+$").unwrap());
const INSTALL_MS: u64 = 10 * 60_000;

pub fn head(cwd: &Path) -> Res<String> {
    git(cwd, &["rev-parse", "HEAD"])
}
/// Tracked files that differ from the commit.
pub fn edited(cwd: &Path) -> Res<Vec<String>> {
    paths(cwd, &["diff", "--name-only", "--no-renames", "-z", "HEAD"])
}
/// Files git does not know and does not ignore.
pub fn untracked(cwd: &Path) -> Res<Vec<String>> {
    paths(cwd, &["ls-files", "--others", "--exclude-standard", "-z"])
}
/// What is in the folder and not in its commit: what is checked here would not be what is merged.
pub fn uncommitted(cwd: &Path, known: &[String]) -> Res<Vec<String>> {
    let mut all = edited(cwd)?;
    all.extend(untracked(cwd)?.into_iter().filter(|f| !known.contains(f)));
    Ok(all)
}
pub fn changed_since(cwd: &Path, before: &str) -> Res<Vec<String>> {
    paths(cwd, &["diff", "--name-only", "--no-renames", "-z", before, "HEAD"])
}
/// Whether factory.json is another one than at the commit, in a commit or in the working copy.
pub fn rewrote(cwd: &Path, before: &str) -> Res<bool> {
    let is = |f: &String| f == FILE;
    Ok(!paths(cwd, &["diff", "--name-only", "--no-renames", "-z", before, "--", FILE])?.is_empty() || changed_since(cwd, before)?.iter().any(is) || untracked(cwd)?.iter().any(is))
}

/// The npm script a command goes through, with its pre and post scripts, as text; "" for none.
fn script(cwd: &Path, command: &[String]) -> Res<String> {
    if command.first().map(String::as_str) != Some("npm") {
        return Ok(String::new());
    }
    let name = if command.get(1).map(String::as_str) == Some("run") { command.get(2).map(String::as_str).unwrap_or("") } else { "test" };
    let text = std::fs::read_to_string(cwd.join("package.json")).map_err(|e| format!("package.json: {e}"))?;
    let package: Value = serde_json::from_str(&text).map_err(|e| format!("package.json: {e}"))?;
    let scripts = &package["scripts"];
    Ok(json!([scripts[format!("pre{name}")], scripts[name], scripts[format!("post{name}")]]).to_string())
}

/// Runs the `setup` of a project that says one. Otherwise it installs its npm dependencies, as its lockfile has them, so that
/// no step finds a folder that cannot build. The error is why it could not.
pub fn install(cwd: &Path, stop: &Stop) -> Res<()> {
    if let Some(setup) = project(cwd, "HEAD")?.and_then(|p| p.setup) {
        let r = run(cwd, &setup, INSTALL_MS, stop)?;
        if !r.ok {
            return Err(r.why);
        }
        // Left as it is, every step after this one would be blamed for it.
        let left = uncommitted(cwd, &[])?;
        return if left.is_empty() { Ok(()) } else { Err(format!("`{}` changed or left files that git does not ignore: {}", setup.join(" "), left.join(", "))) };
    }
    let has = |f: &str| cwd.join(f).exists();
    if !has("package.json") || ["pnpm-lock.yaml", "yarn.lock", "bun.lock", "bun.lockb"].into_iter().any(has) {
        return Ok(());
    }
    let text = std::fs::read_to_string(cwd.join("package.json")).map_err(|e| format!("package.json: {e}"))?;
    let p: Value = serde_json::from_str(&text).map_err(|e| format!("package.json: {e}"))?;
    let needs = ["dependencies", "devDependencies", "optionalDependencies"].iter().any(|k| p[k].as_object().is_some_and(|m| !m.is_empty()));
    if !needs && p.get("workspaces").is_none() {
        return Ok(());
    }
    let locked = has("package-lock.json") || has("npm-shrinkwrap.json");
    // Without a lockfile it writes none: that would be a change nobody asked for.
    let how: &[&str] = if locked { &["ci"] } else { &["install", "--no-package-lock"] };
    let command: Vec<String> = ["npm"].iter().chain(how).chain(&["--no-audit", "--no-fund"]).map(|w| w.to_string()).collect();
    let r = run(cwd, &command, INSTALL_MS, stop)?;
    if r.ok { Ok(()) } else { Err(r.why) }
}

/// Why the tests committed since `before` cannot be locked, or none. `said` is the step's { files, command }.
pub fn problem_with(home: &Path, cwd: &Path, before: &str, said: &Value, stop: &Stop) -> Res<Option<String>> {
    let dirty = git(cwd, &["status", "--porcelain"])?;
    if !dirty.is_empty() {
        return Ok(Some(format!("These changes are not committed:\n{dirty}")));
    }
    let changed = changed_since(cwd, before)?;
    if changed.is_empty() {
        return Ok(Some("No test was committed.".into()));
    }
    if changed.iter().any(|f| f == FILE) {
        return Ok(Some(format!("You changed {FILE}. Only a person may.")));
    }
    let files = texts(said, "files");
    let extra: Vec<_> = changed.into_iter().filter(|f| !files.contains(f)).collect();
    if !extra.is_empty() {
        return Ok(Some(format!("You changed files that are not in `files`: {}. Change tests and what only they use, nothing else, and list all of it.", extra.join(", "))));
    }
    let command = texts(said, "command");
    let own = project(cwd, before)?;
    let word = |n: usize| command.get(n).map(String::as_str).unwrap_or("");
    let allowed = match &own {
        Some(own) => command.starts_with(&own.test),
        None => (word(0) == "npm" && (word(1) == "test" || (word(1) == "run" && command.len() > 2))) || (word(0) == "node" && command.len() > 1),
    };
    if !allowed {
        let must = own.map_or("npm test, npm run <script> or node <file>".into(), |o| format!("{}, with more words after it if you like", o.test.join(" ")));
        return Ok(Some(format!("`command` must be {must}, as a list of words. It was: {}", said["command"])));
    }
    let t = hold::test(home, cwd, &command, stop)?;
    let r = t.ran;
    Ok(if r.late {
        Some(format!("The command did not run to its end. {}", r.why))
    } else if r.ok {
        Some(format!("The new tests pass before the code is written, so they prove nothing. {}", r.why))
    } else if t.refused {
        // Locked, they would fail whatever the builder does.
        Some(format!("The tests seem to fail for what they may not touch, and not for the code that is missing. {}", r.why))
    } else {
        None
    })
}

pub fn lock(cwd: &Path, before: &str, command: &[String]) -> Res<Value> {
    Ok(json!({"at": head(cwd)?, "files": changed_since(cwd, before)?, "command": command, "script": script(cwd, command)?}))
}

/// Deletes what a builder says its change no longer needs, and commits that: the agents cannot delete a file themselves. Only
/// files that git has, so nothing is lost, and nothing that judges the change. The answer is why it was not done, and then
/// nothing was.
pub fn delete(cwd: &Path, held: &Value, wanted: &[String]) -> Res<Option<String>> {
    let own = project(cwd, "HEAD")?;
    let tests = texts(held, "files");
    let mut all: Vec<String> = Vec::new();
    for said in wanted {
        let path = said.trim().trim_start_matches("./").trim_end_matches('/');
        if path.is_empty() || path.starts_with('/') || path.split('/').any(|p| [".", "..", ""].contains(&p)) {
            return Ok(Some(format!("nothing was deleted: \"{said}\" is not a path in this project")));
        }
        // To the letter: a pattern would take more than was named.
        let found = paths(cwd, &["ls-files", "-z", "--", &format!(":(literal){path}")])?;
        if found.is_empty() {
            return Ok(Some(format!("nothing was deleted: git has no {path}")));
        }
        for f in found {
            if f == FILE || TEST_FILE.is_match(&f) || tests.contains(&f) || own.as_ref().is_some_and(|p| p.holds(&f)) {
                return Ok(Some(format!("nothing was deleted: {f} is a test or locked, and only a person may delete that")));
            }
            if !all.contains(&f) {
                all.push(f);
            }
        }
    }
    let literal: Vec<String> = all.iter().map(|f| format!(":(literal){f}")).collect();
    for some in literal.chunks(200) {
        git(cwd, &["rm", "-q", "--"].into_iter().chain(some.iter().map(String::as_str)).collect::<Vec<_>>())?;
    }
    git(cwd, &["commit", "-q", "-m", &format!("Delete what is no longer needed ({} file{})", all.len(), if all.len() == 1 { "" } else { "s" })])?;
    Ok(None)
}

/// What the lock holds and the folder no longer does; empty when it is kept.
pub fn broken(cwd: &Path, held: &Value) -> Res<Vec<String>> {
    let at = s(held, "at");
    let there = paths(cwd, &["ls-tree", "-r", "--name-only", "-z", at])?;
    let own = project(cwd, at)?;
    let listed = |f: &str| own.as_ref().is_some_and(|p| p.holds(f));
    // Against the working copy, so an edit that was not committed counts too.
    let mut changed: Vec<String> = paths(cwd, &["diff", "--name-only", "--no-renames", "-z", at])?
        .into_iter()
        .filter(|f| listed(f) || (there.contains(f) && (array(held, "files").iter().any(|x| x == f) || TEST_FILE.is_match(f))))
        .collect();
    if script(cwd, &texts(held, "command")).ok().as_deref() != Some(s(held, "script")) {
        changed.push("the npm script that runs the tests (package.json)".into());
    }
    Ok(changed)
}
