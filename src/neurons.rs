//! One neuron of a run: `neuron-workshop neuron <name>`, started by the engine, told where it is by WORKSHOP.
use crate::agent::{self, Ask, READ, Shop, object};
use crate::board::{Board, fresh_state};
use crate::live::Live;
use crate::lock::{self, TEST_FILE, install, problem_with, untracked};
use crate::merge::{Merge, merge_tested};
use crate::project::test_command;
use crate::purse::spent;
use crate::serve::{Call, lines, reply, say, serve};
use crate::util::{Res, Stop, array, git, now, paths, read_json, s, save_json, texts};
use crate::{build, review};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub fn neuron(args: &[String]) -> Res<()> {
    let shop = Shop::from_env()?;
    let door = args.get(1).cloned().unwrap_or_default();
    match args.first().map(String::as_str).unwrap_or("") {
        "board" => return board(shop),
        "plan" => serve(move |c| plan(&shop, c)),
        "bench" => serve(move |c| bench(&shop, c)),
        "land" => serve(move |c| land(&shop, c)),
        "tests" => serve(move |c| build::tests(&shop, c)),
        "build" => serve(move |c| build::build(&shop, c)),
        "verify" => serve(move |c| build::verify(&shop, c)),
        "pr" => serve(move |c| review::pr(&shop, c)),
        "sort" => serve(review::sorted),
        "lead" => {
            let newest = Mutex::new(String::new());
            serve(move |c| review::lead(&newest, c))
        }
        "door" => serve(move |c| review::door(&shop, &door, c)),
        "doubt" => serve(move |c| review::doubt(&shop, c)),
        "report" => serve(review::report),
        name => return Err(format!("there is no neuron \"{name}\"")),
    }
    Ok(())
}

/// The board answers one signal at a time and keeps its state in a file, so a workshop can be closed and opened again.
fn board(shop: Shop) -> Res<()> {
    let file = shop.home.join("board.json");
    // One that is there and cannot be read is not written over.
    let state = if file.exists() { read_json(&file).ok_or_else(|| format!("{} cannot be read", file.display()))? } else { fresh_state() };
    save_json(&file, &state)?;
    let home = shop.home.clone();
    let mut board = Board { state, tries: shop.tries, limit: shop.limit, spent: Box::new(move |id| spent(&home, Some(id))), now: Box::new(now) };
    lines(
        100,
        |m| {
            let said = board.decide(&m["payload"]);
            let said = save_json(&file, &board.state).map(|_| said);
            say(&reply(&m["re"], said));
        },
        |_| {},
    );
    Ok(())
}

fn text(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}
fn has(repo: &Path, branch: &str) -> Option<String> {
    git(repo, &["rev-parse", "--verify", "-q", &format!("refs/heads/{branch}")]).ok()
}

fn plan(shop: &Shop, call: Call) -> Res<Option<Value>> {
    let p = call.payload;
    let t = json!({"type": "string"});
    let list = json!({"type": "array", "items": t});
    let schema = object(
        json!({"question": t, "options": list, "cards": {"type": "array", "items": object(json!({"title": t, "text": t, "checks": list}))}, "suggestions": {"type": "array", "items": object(json!({"title": t, "text": t}))}}),
    );
    let mut said = json!({"idea": p["idea"], "answers": p["answers"]});
    if p["lessons"].is_array() {
        said["lessons"] = p["lessons"].clone();
    }
    let prompt = format!("{}\n{}\n", include_str!("../prompts/plan.md"), serde_json::to_string_pretty(&said).unwrap());
    // On the project branch, not on whatever you have checked out.
    let dir = shop.home.join("work/plan");
    if dir.exists() {
        git(&dir, &["checkout", "-q", "--detach", &shop.branch])?;
    } else {
        git(&shop.repo, &["worktree", "add", "-q", "--detach", &text(&dir), &shop.branch])?;
    }
    let j = agent::ask(shop, &Ask { job: "plan", prompt, schema, also: None, system: None, tools: READ, effort: "medium", stall_ms: 300_000, cwd: dir, resume: None }, &call.stop)?.value;
    Ok(Some(json!({"payload": {"card": p["card"], "question": j["question"], "options": j["options"], "cards": j["cards"], "suggestions": j["suggestions"]}})))
}

/// The card's folder, on a branch of its own. Work of an earlier try is moved aside, never deleted.
fn bench(shop: &Shop, call: Call) -> Res<Option<Value>> {
    let mut task = call.payload;
    let there = s(&task, "worktree");
    if !there.is_empty() && Path::new(there).exists() {
        return Ok(Some(json!({"payload": if task["keep"] == true { keep(shop, task, &call.stop)? } else { task }})));
    }
    let id = s(&task, "id");
    let branch = format!("feat/factory-{id}");
    let dir = shop.home.join("work").join(id);
    if has(&shop.repo, &branch).is_some() || dir.exists() {
        let aside = |n: u32| PathBuf::from(format!("{}-try{n}", dir.display()));
        let n = (1..).find(|&n| has(&shop.repo, &format!("{branch}-try{n}")).is_none() && !aside(n).exists()).unwrap();
        if dir.exists() {
            git(&shop.repo, &["worktree", "move", &text(&dir), &text(&aside(n))])?;
        }
        if has(&shop.repo, &branch).is_some() {
            git(&shop.repo, &["branch", "-m", &branch, &format!("{branch}-try{n}")])?;
        }
    }
    let _live = Live::begin(&shop.home, id, "setup", "", None);
    git(&shop.repo, &["worktree", "add", "-q", "-b", &branch, &text(&dir), &shop.branch])?;
    install(&dir, &call.stop).map_err(|why| format!("the dependencies could not be installed: {why}"))?;
    let base = lock::head(&dir)?;
    task["repo"] = json!(shop.repo);
    task["branch"] = json!(branch);
    task["worktree"] = json!(dir);
    task["base"] = json!(base);
    if let Some(l) = task["log"].as_array_mut() {
        l.push(json!(format!("This branch starts at {base}, so the change is `git diff {base}...HEAD`, not a diff with main.")));
    }
    Ok(Some(json!({"payload": task})))
}

/// Tests that were committed and could not be locked: files left lying about are moved out of the project, and then the same
/// rules decide. With `tests` in the task, the build goes straight to the code.
fn keep(shop: &Shop, mut task: Value, stop: &Stop) -> Res<Value> {
    let worktree = PathBuf::from(s(&task, "worktree"));
    let left = shop.home.join("left");
    let to = (1..).map(|n| left.join(format!("{}-{n}", s(&task, "id")))).find(|d| !d.exists()).unwrap();
    for file in untracked(&worktree)? {
        let to = to.join(&file);
        fs::create_dir_all(to.parent().unwrap()).and_then(|_| fs::rename(worktree.join(&file), &to)).map_err(|e| format!("{file}: {e}"))?;
    }
    let before = git(&worktree, &["merge-base", "HEAD", &format!("refs/heads/{}", shop.branch)])?;
    let files = paths(&worktree, &["diff", "--name-only", "--no-renames", "-z", &before, "HEAD"])?;
    // Nobody says any more which files are tests, so only what is plainly one is locked.
    let other: Vec<&str> = files.iter().filter(|f| !TEST_FILE.is_match(f)).map(String::as_str).collect();
    if !other.is_empty() {
        return Err(format!("its tests cannot be kept, because it also changed {}", other.join(", ")));
    }
    let command = test_command(&worktree, &before)?.unwrap_or(vec!["npm".into(), "test".into()]);
    if let Some(problem) = problem_with(&shop.home, &worktree, &before, &json!({"files": files, "command": command}), stop)? {
        return Err(format!("its tests cannot be kept: {problem}"));
    }
    let mut log: Vec<Value> = array(&task, "log").iter().filter(|l| !l.as_str().unwrap_or("").starts_with("stopped: ")).cloned().collect();
    log.push(json!(format!("tests: kept from a try that stopped: {}", files.join(", "))));
    task["tests"] = lock::lock(&worktree, &before, &command)?;
    task["leftovers"] = json!([]);
    task["log"] = json!(log);
    task.as_object_mut().unwrap().shift_remove("keep");
    Ok(task)
}

/// Merges the reviewed commit in a folder of its own, tests what came out, and only then moves the project branch.
fn land(shop: &Shop, call: Call) -> Res<Option<Value>> {
    let p = &call.payload;
    let (card, task) = (&p["card"], &p["task"]);
    let (commit, branch, worktree) = (s(task, "commit"), s(task, "branch"), PathBuf::from(s(task, "worktree")));
    let tip = git(&shop.repo, &["rev-parse", &format!("refs/heads/{}", shop.branch)])?;
    let done = |at: &str| {
        if worktree.exists() {
            let _ = git(&shop.repo, &["worktree", "remove", &text(&worktree)]); // not forced: a file nobody committed keeps it
        }
        if !worktree.exists() {
            let _ = git(&shop.repo, &["update-ref", "-d", &format!("refs/heads/{branch}"), commit]);
        }
        Ok(Some(json!({"payload": {"card": card, "commit": at}})))
    };
    let clash = |why: String| Ok(Some(json!({"payload": {"card": card, "clash": why}})));
    if git(&shop.repo, &["merge-base", commit, &tip])? == commit {
        return done(&tip);
    }
    if has(&shop.repo, branch).as_deref() != Some(commit) {
        return clash(format!("{branch} is no longer the commit you approved."));
    }
    let command = texts(&task["tests"], "command");
    let id = s(card, "id");
    let merge = Merge {
        home: &shop.home,
        repo: &shop.repo,
        branch: &shop.branch,
        dir: &shop.home.join("work/merge"),
        tip: &tip,
        commit,
        message: &format!("{} ({id})", s(p, "title")),
        note: id,
        ff: false,
        command: (!command.is_empty()).then_some(command),
    };
    let _live = Live::begin(&shop.home, id, "merge", "", None);
    match merge_tested(&merge, &call.stop)? {
        Ok(at) => done(&at),
        Err(why) => clash(why),
    }
}
