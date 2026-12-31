//! One card built: the tests are written first and locked, then the code is written, then it is checked. Each is asked of an
//! agent, and what follows from the answer is decided here.
//!
//! The task rides from step to step: { id, ask, spec, worktree, branch, route, log, sessions, totals, costUsd, … }.
use crate::agent::{self, Answer, Ask, CHECK, Shop, WRITE, object};
use crate::hold;
use crate::live::Live;
use crate::lock::{broken, changed_since, delete, edited, head, lock, problem_with, rewrote, uncommitted, untracked};
use crate::look::{self, Looked};
use crate::project::page;
use crate::serve::Call;
use crate::util::{Res, Stop, array, git, paths, s, texts};
use serde_json::{Value, json};
use std::path::PathBuf;

const MAX_TESTS: usize = 2;
const STALL_MS: u64 = 660_000;
/// An agent wrote the file that says what agents may run. Not sent back: the next one would run on what it says.
const REWROTE: &str = "an agent changed factory.json, which only a person may";

fn log(t: &mut Value, line: String) {
    if let Some(l) = t["log"].as_array_mut() {
        l.push(json!(line))
    }
}
fn on(t: &mut Value, step: &str) {
    if let Some(r) = t["route"].as_array_mut() {
        r.push(json!(step))
    }
}
/// A task that ends without a result, and why.
fn stopped(mut t: Value, why: String) -> Res<Option<Value>> {
    t["stopped"] = json!(true);
    log(&mut t, format!("stopped: {why}"));
    t["why"] = json!(why);
    Ok(Some(json!({"payload": t})))
}
fn spent(t: &mut Value, step: &str, a: &Answer) {
    t["sessions"][step] = json!(a.session);
    t["totals"][&a.session] = json!(a.total);
    t["costUsd"] = json!(((t["costUsd"].as_f64().unwrap_or(0.0) + a.usd) * 1e4).round() / 1e4);
    if let Some(why) = &a.retried {
        t["retried"][step] = json!(why);
    }
}
fn without(t: &Value, keys: &[&str]) -> Value {
    let mut t = t.clone();
    if let Some(m) = t.as_object_mut() {
        for k in keys {
            m.shift_remove(*k);
        }
    }
    t
}

fn judge(shop: &Shop, step: &str, t: &Value, stop: &Stop) -> Res<Answer> {
    let text = json!({"type": "string"});
    let texts = json!({"type": "array", "items": text});
    let (said, tools, effort, schema) = match step {
        "tests" => (include_str!("../prompts/tests.md"), WRITE, "medium", object(json!({"summary": text, "files": texts, "command": texts}))),
        "build" => (
            include_str!("../prompts/build.md"),
            WRITE,
            "high",
            object(json!({"summary": text, "files": texts, "delete": texts, "tests": text, "suggestions": {"type": "array", "items": object(json!({"title": text, "text": text}))}})),
        ),
        _ => (include_str!("../prompts/verify.md"), CHECK, "medium", object(json!({"passed": {"type": "boolean"}, "checks": texts, "setup": text}))),
    };
    // The fields for a person are not for the agent.
    let shown = serde_json::to_string_pretty(&without(t, &["title", "notes", "options", "proposal"])).unwrap();
    let prompt = format!("{}\n\n{}\n\nThe task, as it reaches you:\n\n{shown}\n", include_str!("../prompts/_factory.md").trim(), said.trim());
    // Tests and build go on from their own last try; the check starts fresh on purpose.
    let resume = t["sessions"][step].as_str().filter(|_| step != "verify").map(|id| (id.to_string(), t["totals"][id].as_f64().unwrap_or(0.0)));
    let also = (step == "verify" && t["look"].is_object()).then(|| look::folder(&shop.home, s(t, "id")));
    agent::ask(shop, &Ask { job: step, prompt, schema, system: None, tools, effort, stall_ms: STALL_MS, cwd: folder(t), also, resume }, stop)
}
fn folder(t: &Value) -> PathBuf {
    s(t, "worktree").into()
}

/// The tests, written before the code by a session of their own, seen to fail and locked.
pub fn tests(shop: &Shop, call: Call) -> Res<Option<Value>> {
    let mut t = call.payload;
    // A rebuild is held to the tests of the first build.
    if t["tests"].is_object() || t["builds"].as_i64().is_some_and(|n| n > 0) {
        return Ok(Some(json!({"payload": t})));
    }
    let dir = folder(&t);
    let before = head(&dir)?;
    let mut problem = String::new();
    for _ in 0..MAX_TESTS {
        let mut shown = t.clone();
        if !problem.is_empty() {
            shown["testsProblem"] = json!(problem);
        }
        let j = judge(shop, "tests", &shown, &call.stop)?;
        spent(&mut t, "tests", &j);
        let summary = s(&j.value, "summary");
        if rewrote(&dir, &before)? {
            on(&mut t, "tests");
            return stopped(t, REWROTE.into());
        }
        if array(&j.value, "files").is_empty() && git(&dir, &["status", "--porcelain"])?.is_empty() && changed_since(&dir, &before)?.is_empty() {
            on(&mut t, "tests");
            t["tests"] = json!({"none": summary});
            log(&mut t, format!("tests: none written: {summary}"));
            return Ok(Some(json!({"payload": t})));
        }
        match problem_with(&shop.home, &dir, &before, &j.value, &call.stop)? {
            Some(why) => problem = why,
            None => {
                on(&mut t, "tests");
                t["tests"] = lock(&dir, &before, &texts(&j.value, "command"))?;
                t["leftovers"] = json!(untracked(&dir)?);
                log(&mut t, format!("tests: {summary}"));
                return Ok(Some(json!({"payload": t})));
            }
        }
    }
    on(&mut t, "tests");
    stopped(t, format!("the tests could not be locked: {problem}"))
}

pub fn build(shop: &Shop, call: Call) -> Res<Option<Value>> {
    if call.payload["stopped"] == true {
        return Ok(Some(json!({"payload": call.payload})));
    }
    // Only the check is asked again: the code is there.
    if call.payload["recheck"] == true {
        return Ok(Some(json!({"payload": without(&call.payload, &["recheck", "verified", "look"])})));
    }
    // What failed the last build is shown to this one, and is not a verdict on it.
    let mut t = without(&call.payload, &["verified", "look"]);
    let mut shown = t.clone();
    if call.payload["verified"]["passed"] == false {
        shown["verified"] = call.payload["verified"].clone();
    }
    let dir = folder(&t);
    let before = head(&dir)?;
    let j = judge(shop, "build", &shown, &call.stop)?;
    on(&mut t, "build");
    spent(&mut t, "build", &j);
    let builds = t["builds"].as_i64().unwrap_or(0) + 1;
    t["builds"] = json!(builds);
    t["built"] = j.value.clone();
    // From here on the task is about this commit: it is what the tests run on, the check and the review read, and what is merged.
    t["commit"] = json!(head(&dir)?);
    let failed = |mut t: Value, why: String| {
        t["verified"] = json!({"passed": false, "checks": [why]});
        Ok(Some(json!({"payload": t})))
    };
    if rewrote(&dir, &before)? {
        return stopped(t, REWROTE.into());
    }
    let locked = t["tests"]["at"].is_string();
    if locked {
        let touched = broken(&dir, &t["tests"])?;
        if !touched.is_empty() {
            return stopped(t, format!("the builder changed locked tests: {}", touched.join(", ")));
        }
    }
    let loose = uncommitted(&dir, &texts(&t, "leftovers"))?;
    if !loose.is_empty() {
        return failed(t, format!("not committed: {}. Commit it, delete it or have git ignore it", loose.join(", ")));
    }
    let unwanted = self::texts(&j.value, "delete");
    if !unwanted.is_empty() {
        if let Some(why) = delete(&dir, &t["tests"], &unwanted)? {
            return failed(t, why);
        }
        t["commit"] = json!(head(&dir)?);
    }
    // All that is gone since the card began, so that you see it when you are asked.
    if let Some(base) = t["base"].as_str() {
        t["deleted"] = json!(paths(&dir, &["diff", "--name-only", "-M", "--diff-filter=D", "-z", base, "HEAD"])?);
    }
    if builds == 1 && t["commit"] == before.as_str() {
        return failed(t, "nothing was committed".into());
    }
    if !locked {
        return Ok(Some(json!({"payload": t})));
    }
    let command = texts(&t["tests"], "command");
    let live = Live::begin(&shop.home, s(&t, "id"), "run-tests", &command.join(" "), None);
    let r = hold::test(&shop.home, &dir, &command, &call.stop)?.ran;
    if !r.ok {
        live.failed(&r.why);
    }
    drop(live);
    // What a test run leaves behind is not the next builder's doing.
    t["leftovers"] = json!(untracked(&dir)?);
    if r.ok { Ok(Some(json!({"payload": t}))) } else { failed(t, format!("the locked tests fail: {}", r.why)) }
}

pub fn verify(shop: &Shop, call: Call) -> Res<Option<Value>> {
    let mut t = call.payload;
    // Stopped, or the locked tests already said no: no need to pay for a judgement.
    if t["stopped"] == true || t["verified"].is_object() {
        return Ok(Some(json!({"payload": t})));
    }
    let dir = folder(&t);
    if let Some(page) = page(&dir, "HEAD")? {
        match look::look(&shop.home, s(&t, "id"), &dir, s(&t, "commit"), &page, &call.stop)? {
            Looked::Seen(seen) => t["look"] = seen,
            Looked::Broken(why) => {
                on(&mut t, "look");
                t["verified"] = json!({"passed": false, "checks": [why]});
                t["leftovers"] = json!(untracked(&dir)?);
                return Ok(Some(json!({"payload": t})));
            }
            Looked::Setup(why) => {
                on(&mut t, "look");
                t["leftovers"] = json!(untracked(&dir)?);
                return stopped(t, format!("{}: {why}", crate::board::UNCHECKED));
            }
        }
        on(&mut t, "look");
    }
    let j = judge(shop, "verify", &t, &call.stop)?;
    on(&mut t, "verify");
    spent(&mut t, "verify", &j);
    let setup = s(&j.value, "setup").to_string();
    // Its tools can write. If it did, its verdict is about something else than the commit.
    let moved = if head(&dir)? == s(&t, "commit") { edited(&dir)? } else { vec!["the commit".into()] };
    if !moved.is_empty() {
        let mut checks = array(&j.value, "checks").to_vec();
        checks.push(json!(format!("verify changed {}, so it did not check the commit", moved.join(", "))));
        t["verified"] = json!({"passed": false, "checks": checks});
    } else {
        t["verified"] = json!({"passed": j.value["passed"] == true && setup.is_empty(), "checks": j.value["checks"], "commit": t["commit"]});
        // Building the same change again would not mend the checkout.
        if !setup.is_empty() {
            return stopped(t, format!("{}: {setup}", crate::board::UNCHECKED));
        }
    }
    t["leftovers"] = json!(untracked(&dir)?);
    Ok(Some(json!({"payload": t})))
}
