//! A project that is opened, found again, connected to a made-up GitHub, and set up from nothing.
mod common;
use common::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use workshop::home::{Open as Ask, Project, open_project};
use workshop::scripted::{scripted, until, write};
use workshop::server::ask;
use workshop::start::{Person, Ready, start};
use workshop::util::{array, git, read_json, s};
use workshop::workshop::Workshop;

struct Site {
    hub: Hub,
    ask: Ask,
    repo: PathBuf,
    open: Vec<Arc<Workshop>>,
    dir: Dir,
}
impl Site {
    fn new(issues: Value) -> Site {
        let dir = Dir::new();
        let hub = Hub::new(&dir, issues);
        let (repo, claude) = scripted(&dir.0, 0.01).unwrap();
        g(&repo, "remote add origin git@github.com:example/bill.git");
        g(&repo, "push -q origin main");
        let ask = Ask { folder: repo.clone(), claude, dollars: 0.0, branch: None, github: None, notify: None, notify_text: false, projects: dir.at("projects"), agents: dir.at("agents.json") };
        Site { hub, ask, repo, open: vec![], dir }
    }
    fn open(&mut self, more: impl FnOnce(&mut Ask)) -> Result<Project, String> {
        let mut a = self.ask.clone();
        more(&mut a);
        let p = open_project(a)?;
        self.open.push(p.w.clone());
        Ok(p)
    }
}
impl Drop for Site {
    fn drop(&mut self) {
        for w in &self.open {
            w.close();
        }
    }
}
fn ok(url: &str, method: &str, path: &str, body: Option<Value>) -> Value {
    ask(url, method, path, body).unwrap()
}
fn issue(number: u64, title: &str, body: &str, by: &str, edited: Option<&str>) -> Value {
    json!({"number": number, "title": title, "body": body, "lastEditedAt": edited, "timelineItems": {"nodes": [{"__typename": "LabeledEvent", "createdAt": "2026-12-01T10:00:00Z", "actor": {"login": by}, "label": {"name": "workshop"}}]}})
}
fn flag<'a>(a: &'a [String], f: &str) -> &'a str {
    &a[a.iter().position(|x| x == f).unwrap() + 1]
}

#[test]
fn closed_and_opened_again_it_goes_on_where_it_was_with_new_money() {
    let mut t = Site::new(json!([]));
    let first = t.open(|a| a.dollars = 2.0).unwrap();
    first.w.add(json!({"title": "Say what each person owes"}));
    until(5000, || first.w.cards().first().cloned()).unwrap();
    first.w.go("c1", "ready");
    gets(&first.w, "c1", "Approve");
    let open = first.home.join("open.json");
    assert_eq!(s(&read_json(&open).unwrap(), "url"), first.page.url);
    use std::os::unix::fs::PermissionsExt;
    assert_eq!((fs::metadata(&open).unwrap().permissions().mode() & 0o777, fs::metadata(&first.home).unwrap().permissions().mode() & 0o777), (0o600, 0o700));
    let src = t.repo.join("src");
    has(&t.open(|a| a.folder = src).err().unwrap(), "open already"); // the same project, from a folder in it
    let (home, cost) = (first.home.clone(), first.w.spent(None));
    first.w.close();
    first.wait();
    assert!(!open.exists());

    has(&t.open(|a| a.branch = Some("other".into())).err().unwrap(), "chosen the first time");
    let second = t.open(|_| {}).unwrap(); // no money: a merge needs none
    assert_eq!((second.again, &second.home, second.w.total), (true, &home, Some(cost)));
    until(10_000, || second.w.choose("c1", "land").ok()).unwrap();
    gets(&second.w, "c1", "Done");
    has(&git(&t.repo, &["log", "-1", "--format=%s", "workshop"]).unwrap(), "Say what each person owes");
}
#[test]
fn without_money_no_agent_is_asked_and_what_cannot_be_opened_is_refused() {
    let mut t = Site::new(json!([]));
    let mark = t.dir.at("asked");
    let p = t.open(|a| a.claude = vec!["/bin/sh".into(), "-c".into(), format!("touch '{}'", mark.display())]).unwrap();
    p.w.idea("Anything");
    gets(&p.w, "i1", "Asking");
    has(s(&p.w.card("i1"), "why"), "reached its limit of $0.00");
    assert!(!mark.exists());
    let (dir, empty) = (t.dir.0.clone(), t.dir.at("empty"));
    has(&t.open(|a| a.folder = dir.clone()).err().unwrap(), "not in a git repository");
    git(&dir, &["init", "-q", "empty"]).unwrap();
    has(&t.open(|a| a.folder = empty).err().unwrap(), "no commit yet");
}

#[test]
fn an_issue_becomes_a_card_is_built_and_goes_out_as_a_pull_request_that_closes_it() {
    let mut t = Site::new(json!([
        issue(5, "Say what each person owes", "- [ ] owes Ann 334 is \"Ann owes 3.34\"", "you", None),
        issue(6, "Labelled by another", "x", "someone", None),
        issue(7, "Changed since", "x", "you", Some("2026-12-02T10:00:00Z")),
    ]));
    let p = t.open(|a| (a.dollars, a.github) = (2.0, Some(true))).unwrap();
    let (w, url) = (p.w.clone(), p.page.url.clone());
    let hub = w.github.get().unwrap();
    until(5000, || w.cards().first().cloned()).unwrap();
    hub.look(); // again: it is not doubled
    std::thread::sleep(std::time::Duration::from_millis(300));
    let c = &w.cards()[0];
    assert_eq!((w.cards().len(), &c["issue"], &c["from"], &c["column"], array(c, "checks").len()), (1, &json!(5), &json!("#5"), &json!("Backlog"), 1));
    assert_eq!(w.spent(None), 0.0); // nothing starts by itself
    let notes = hub.view()["notes"].to_string();
    has(&notes, "#6 was not labelled by you");
    has(&notes, "#7 was edited after it was labelled");

    let publish = |commit: &Value| ok(&url, "POST", "/do", Some(json!({"do": "publish", "commit": commit})));
    let none = ok(&url, "GET", "/publish", None);
    assert_eq!((&none["ok"], &none["commits"]), (&json!(true), &json!([])));
    has(s(&publish(&none["commit"]), "why"), "has all of it already");

    w.go("c1", "ready");
    gets(&w, "c1", "Approve");
    until(5000, || w.choose("c1", "land").ok()).unwrap();
    gets(&w, "c1", "Done");
    let nothing_there = || assert!(t.hub.there("rev-parse --verify -q workshop").is_err());
    nothing_there(); // merged here, and nothing went out

    let main = t.hub.there("rev-parse main").unwrap();
    let p = ok(&url, "GET", "/publish", None);
    assert_eq!((s(&p, "slug"), s(&p, "visibility"), &p["cards"], p.get("pr")), ("example/bill", "public", &json!([{"id": "c1", "title": "Say what each person owes", "issue": 5}]), None));
    assert_eq!(array(&p, "commits").len(), 1);
    for other in [json!("another"), Value::Null] {
        has(s(&publish(&other), "why"), "not what you were shown");
    }
    nothing_there();
    assert_eq!(publish(&p["commit"]), json!({"ok": true, "url": "https://github.com/example/bill/pull/12"}));
    assert_eq!((t.hub.there("rev-parse workshop").unwrap(), t.hub.there("rev-parse main").unwrap()), (s(&p, "commit").into(), main));
    let made = &t.hub.asked("pr create")[0];
    assert_eq!([flag(made, "-R"), flag(made, "--head"), flag(made, "--base"), flag(made, "--title")], ["example/bill", "workshop", "main", "Say what each person owes"]);
    has(flag(made, "--body"), "closes #5");
    publish(&p["commit"]); // the pull request is there: it is brought up to date
    assert_eq!((t.hub.asked("pr create").len(), t.hub.asked("pr edit").len()), (1, 1));

    // The checks run there. What failed is one card, once all of them are over, and it is not started by itself.
    let check = |name: &str, status: &str, how: &str| json!({"__typename": "CheckRun", "name": name, "status": status, "conclusion": how, "detailsUrl": "https://github.com/example/bill/actions/runs/3/job/44"});
    let says = |all: Value| {
        t.hub.put("checks", &all.to_string());
        hub.look();
        std::thread::sleep(std::time::Duration::from_millis(300));
        (hub.view()["checks"]["state"].clone(), w.cards().len())
    };
    let before = w.cards().len();
    t.hub.put("log", "test\tRun tests\t2026-12-30T10:00:00.1Z \u{1b}[31mBen owes 3.33, and not 3.34\u{1b}[0m\n");
    assert_eq!(says(json!([check("lint", "COMPLETED", "SUCCESS")])), (json!("passed"), before));
    assert_eq!(says(json!([check("test", "COMPLETED", "FAILURE"), check("lint", "IN_PROGRESS", "")])), (json!("running"), before));
    assert_eq!(says(json!([check("test", "COMPLETED", "FAILURE"), check("lint", "COMPLETED", "SUCCESS")])), (json!("failed"), before + 1));
    hub.look(); // again: it is not doubled
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert_eq!(w.cards().len(), before + 1);
    let mend = w.cards().last().unwrap().clone();
    assert_eq!((&mend["column"], &mend["from"], &mend["ci"]), (&json!("Backlog"), &json!("the checks on GitHub"), &p["commit"]));
    has(s(&mend, "title"), "test");
    has(s(&mend, "text"), "test:\nBen owes 3.33, and not 3.34");
    assert_eq!(flag(&t.hub.asked("run view")[0], "--job"), "44");

    // Somebody else pushed to the branch meanwhile: that is not overwritten.
    let other = t.hub.there("-c user.name=x -c user.email=x@example.com commit-tree main^{tree} -m theirs").unwrap();
    t.hub.there(&format!("update-ref refs/heads/workshop {other}")).unwrap();
    assert_eq!(publish(&p["commit"])["ok"], false);
    assert_eq!(t.hub.there("rev-parse workshop").unwrap(), other);
    // Nor are its checks ours to mend, also when no other such card is open.
    w.go(s(&mend, "id"), "drop");
    until(5000, || (w.card(s(&mend, "id"))["column"] == "Dropped").then_some(())).unwrap();
    assert_eq!(says(json!([check("test", "COMPLETED", "FAILURE")])), (json!("failed"), before + 1));
    assert_eq!(hub.view()["checks"]["ours"], false);
}
#[test]
fn an_issue_that_was_split_is_closed_by_its_last_card_and_a_suggestion_is_posted_once_on_a_press() {
    let mut t = Site::new(json!([issue(5, "Let friends split a bill", "Put new features in new issues.", "you", None)]));
    let p = t.open(|a| (a.dollars, a.github) = (20.0, Some(true))).unwrap();
    let (w, url) = (p.w.clone(), p.page.url.clone());
    until(5000, || w.cards().first().cloned()).unwrap();
    let act = |v: Value| ok(&url, "POST", "/do", Some(v));
    assert_eq!(w.spent(None), 0.0); // not even planned by itself
    act(json!({"do": "plan", "id": "c1"}));
    gets(&w, "i2", "Asking");
    until(5000, || w.choose("i2", "option0").ok()).unwrap();
    gets(&w, "i2", "Planned");
    assert_eq!(w.card("c1")["into"], json!(["c3", "c4", "c5"]));

    // Nothing was posted yet. Two presses at once make one issue.
    assert!(t.hub.asked("issue create").is_empty());
    let press = || act(json!({"do": "suggestion", "id": "s6", "to": "issue"}));
    let both = std::thread::scope(|x| [x.spawn(press), x.spawn(press)].map(|h| h.join().unwrap()["ok"].clone()));
    assert_eq!(both.iter().filter(|ok| **ok == true).count(), 1);
    assert_eq!(press()["ok"], false);
    let made = t.hub.asked("issue create");
    assert_eq!((made.len(), flag(&made[0], "-R"), flag(&made[0], "--title")), (1, "example/bill", "Remember who paid last"));
    assert_eq!(flag(&made[0], "--body"), "So that friends can take turns. See #\u{200b}1, @\u{200b}someone.");
    assert!(!made[0].contains(&"--label".into()));

    let merge = |id: &str| {
        w.go(id, "ready");
        until(40_000, || ["Approve", "Stuck"].contains(&s(&w.card(id), "column")).then_some(())).unwrap();
        if w.card(id)["column"] == "Stuck" {
            until(5000, || w.choose(id, "again").ok()).unwrap(); // the script's first try at this one breaks a test
            gets(&w, id, "Approve");
        }
        until(5000, || w.choose(id, "land").ok()).unwrap();
        gets(&w, id, "Done");
    };
    let publish = || {
        let p = ok(&url, "GET", "/publish", None);
        assert_eq!(act(json!({"do": "publish", "commit": p["commit"]}))["ok"], true);
        p["closes"].clone()
    };
    merge("c3");
    assert_eq!(publish(), json!([]));
    let body = flag(&t.hub.asked("pr create")[0], "--body").to_string();
    has(&body, "(part of #5)");
    assert!(!body.contains("closes"), "{body}");
    merge("c4");
    merge("c5");
    assert_eq!(publish(), json!([5]));
    has(flag(&t.hub.asked("pr edit")[0], "--body"), "closes #5");
}
#[test]
fn github_is_remembered_forgotten_when_told_and_refused_where_it_cannot_be() {
    let mut t = Site::new(json!([]));
    for (github, on) in [(None, false), (Some(true), true), (None, true), (Some(false), false), (None, false)] {
        let p = t.open(|a| a.github = github).unwrap();
        assert_eq!(p.w.github.get().is_some(), on);
        p.w.close();
        p.wait();
    }
    assert_eq!(t.hub.asked("repo view").len(), 2);
    let no = |t: &mut Site| t.open(|a| a.github = Some(true)).err().unwrap();
    t.hub.put("base", "workshop");
    has(&no(&mut t), "is the default branch of example/bill");
    t.hub.put("base", "main");
    g(&t.repo, "config remote.origin.pushurl git@github.com:another/place.git");
    has(&no(&mut t), "pushed to git@github.com:another/place");
    g(&t.repo, "config --unset remote.origin.pushurl");
    g(&t.repo, "config remote.origin.url https://someone:secret@example.com/bill.git");
    let why = no(&mut t);
    has(&why, "needs a remote \"origin\" on github.com");
    assert!(!why.contains("secret"));
}
#[test]
fn the_latest_comes_in_when_it_is_tested_and_not_when_it_breaks_clashes_or_has_moved() {
    let mut t = Site::new(json!([]));
    git(&t.dir.0, &["clone", "-q", "hub/bare.git", "other"]).unwrap(); // another person's checkout
    let other = t.dir.at("other");
    g(&other, "config user.name Ann");
    g(&other, "config user.email ann@example.com");
    let push = |file: &str, text: &str| {
        let at = commit(&other, &[(file, text)], &format!("Change {file}"));
        g(&other, "push -q -f origin HEAD:main");
        at
    };
    let p = t.open(|a| a.github = Some(true)).unwrap();
    let hub = p.w.github.get().unwrap();
    let url = &p.page.url;
    let take = |commit: &Value| ok(url, "POST", "/do", Some(json!({"do": "latest", "commit": commit})));
    let bring = || take(&ok(url, "GET", "/latest", None)["commit"]);
    let at = |b: &str| g(&t.repo, &format!("rev-parse {b}"));
    let main = at("main");
    has(s(&bring(), "why"), "has all of it already");

    let one = push("notes.md", "one\n");
    hub.look();
    assert_eq!(hub.view()["behind"], 1);
    let n = ok(url, "GET", "/latest", None);
    assert_eq!((array(&n, "commits").len(), &n["rules"], at("workshop")), (1, &json!(false), main.clone())); // looking changes nothing
    has(n["commits"][0].as_str().unwrap(), "Ann: Change notes.md");
    has(s(&take(&Value::Null), "why"), "not what you were shown");
    assert_eq!(take(&n["commit"]), json!({"ok": true, "commit": one})); // nothing of ours: no merge commit
    assert_eq!((at("workshop"), at("main"), &hub.view()["behind"]), (one.clone(), main.clone(), &json!(0)));

    push("test/broken.test.sh", "is broken yes no\n");
    has(s(&bring(), "why"), "The tests fail on the merged code");
    assert_eq!((at("workshop"), hub.busy(), g(&t.repo, "worktree list").lines().count()), (one.clone(), false, 1));

    // A change of ours to the same line.
    g(&other, &format!("reset -q --hard {one}"));
    g(&t.repo, "checkout -q -b own workshop");
    commit(&t.repo, &[("notes.md", "ours\n")], "Ours");
    g(&t.repo, "branch -f workshop own");
    push("notes.md", "theirs\n");
    has(s(&bring(), "why"), "no longer fits the project branch: notes.md");

    g(&other, &format!("reset -q --hard {one}"));
    push("factory.json", "{ \"test\": \"sh test.sh\" }\n");
    assert_eq!(ok(url, "GET", "/latest", None)["rules"], true);
    assert_eq!(bring()["ok"], true);
    assert_eq!((g(&t.repo, "show workshop:notes.md"), git(&t.repo, &["log", "-1", "--format=%s", "workshop"]).unwrap(), at("main")), ("ours".into(), "Bring in the latest of main".into(), main));
}

#[test]
fn it_runs_by_itself_is_seen_and_closed_from_anywhere_and_publishes_only_with_yes() {
    let t = Site::new(json!([]));
    let words: Vec<String> = t.ask.claude.iter().map(|w| format!("'{w}'")).collect();
    let bin = t.dir.program("bin/claude", &format!("#!/bin/sh\nexec {} \"$@\"\n", words.join(" ")));
    let repo = t.repo.to_str().unwrap();
    let run = |args: &[&str]| {
        let out = std::process::Command::new(EXE)
            .args(args)
            .env("HOME", &t.dir.0)
            .env("PATH", format!("{}:{}", bin.parent().unwrap().display(), std::env::var("PATH").unwrap()))
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        (out.status.code().unwrap(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
    };
    struct Close<'a>(&'a dyn Fn());
    impl Drop for Close<'_> {
        fn drop(&mut self) {
            (self.0)()
        }
    }
    let end = || drop(run(&["close", repo, "--now"]));
    let _close = Close(&end);
    has(&run(&["models", repo, "plan=haiku"]).1, "plan    haiku");
    has(&run(&["start", repo]).1, "run it in a terminal");
    for bad in [&["open", repo, "--limit", "-1"][..], &["open", repo, "--limt", "3"], &["dance", repo], &["open"], &["demo", "--with", "claude"]] {
        assert_eq!(run(bad).0, 2, "{bad:?}");
    }
    let (code, text) = run(&["open", repo, "--limit", "2", "--github", "--quiet"]);
    assert_eq!(code, 0, "{text}");
    has(&text, "may spend $2.00");
    has(&text, "runs by itself");
    assert!(!text.contains("Ctrl-C"));
    has(&run(&["list"]).1, "http://127.0.0.1");
    has(&run(&["open", repo]).1, "open already");
    // The command that started it is over, and it answers.
    let url = text.split_whitespace().find(|w| w.starts_with("http:")).unwrap();
    assert_eq!(ok(url, "POST", "/do", Some(json!({"do": "idea", "text": "let friends split a bill"}))), json!({"ok": true}));
    has(s(&ok(url, "POST", "/do", Some(json!({"do": "model", "job": "build", "who": "nobody:x"}))), "why"), "no agent");
    until(15_000, || run(&["board", repo]).1.contains("Who pays the extra cent").then_some(())).unwrap(); // the terminal board reads it

    commit(&t.repo, &[("mine.txt", "never pushed\n")], "A commit of your own");
    g(&t.repo, "branch -f workshop main");
    let shown = run(&["publish", repo]).1;
    for part in ["example/bill (public)", "A commit of your own", "Nothing was pushed"] {
        has(&shown, part);
    }
    assert!(t.hub.there("rev-parse --verify -q workshop").is_err());
    has(&run(&["publish", repo, "--yes"]).1, "Published: https:");
    assert_eq!(t.hub.there("rev-parse workshop").unwrap(), g(&t.repo, "rev-parse main"));

    has(&run(&["close", repo]).1, "Closed");
    has(&run(&["close", repo]).1, "No workshop is open");
}

/// Answers by the question; every other one with Enter.
struct Scripted<'a> {
    answers: HashMap<&'a str, &'a str>,
    asked: Vec<String>,
    said: String,
    hub: &'a Hub,
}
impl Person for Scripted<'_> {
    fn ask(&mut self, q: &str, or: &str) -> String {
        self.asked.push(q.into());
        self.answers.iter().find(|(k, _)| q.contains(*k)).map_or(or, |(_, a)| a).to_string()
    }
    fn say(&mut self, l: &str) {
        self.said += &format!("{l}\n");
    }
    fn hand(&mut self, _: &[&str]) -> bool {
        self.hub.put("signed", "");
        true
    }
}
struct New {
    hub: Hub,
    folder: PathBuf,
    _dir: Dir,
}
impl New {
    fn with(files: &[(&str, &str)]) -> New {
        let dir = Dir::new();
        let n = New { hub: Hub::new(&dir, json!([])), folder: dir.at("My bill"), _dir: dir };
        fs::create_dir(&n.folder).unwrap();
        for (f, text) in files {
            write(&n.folder.join(f), text).unwrap();
        }
        n
    }
    fn start(&self, answers: &[(&'static str, &'static str)]) -> (Option<Ready>, Scripted<'_>) {
        self.start_in(&self.folder, answers)
    }
    fn start_in(&self, folder: &Path, answers: &[(&'static str, &'static str)]) -> (Option<Ready>, Scripted<'_>) {
        let mut p = Scripted { answers: answers.iter().copied().collect(), asked: vec![], said: String::new(), hub: &self.hub };
        (start(folder, &mut p).unwrap(), p)
    }
    fn named(&self) {
        g(&self.folder, "init -q -b main");
        g(&self.folder, "config user.name Example");
        g(&self.folder, "config user.email me@example.com");
        commit(&self.folder, &[], "all");
    }
}
const ME: [(&str, &str); 2] = [("Your name", "Example"), ("Your address", "me@example.com")];

#[test]
fn a_folder_gets_a_history_without_what_looks_like_a_secret_and_nothing_is_asked_twice() {
    let key = format!("ghp_{}", "a1".repeat(18));
    let n = New::with(&[
        ("src/a.c", "int a;\n"),
        ("Makefile", "test:\n\ttrue\n"),
        (".env", "KEY=1\n"),
        (".env.example", "KEY=\n"),
        ("deploy key.pem", "x\n"),
        ("src/config.js", &format!("const k = '{key}';\n")),
        ("inner/x", "1"),
    ]);
    git(&n.folder, &["init", "-q", "inner"]).unwrap();
    let (r, p) = n.start(&[ME[0], ME[1], ("dollars", "3")]);
    assert_eq!(r, Some(Ready { repo: n.folder.clone(), dollars: 3.0, github: false }));
    assert_eq!(g(&n.folder, "ls-tree -r --name-only HEAD").lines().collect::<Vec<_>>(), [".env.example", ".gitignore", "Makefile", "factory.json", "src/a.c"]);
    assert_eq!(serde_json::from_str::<Value>(&g(&n.folder, "show HEAD:factory.json")).unwrap(), json!({"test": "make test", "run": ["make"], "locked": ["Makefile"]}));
    assert_eq!(g(&n.folder, "status --porcelain"), "");
    for f in [".env", "deploy key.pem", "src/config.js", "inner/x"] {
        assert!(n.folder.join(f).exists(), "{f}");
    }
    has(&p.said, "deploy key.pem  looks like a secret");
    has(&p.said, "src/config.js  has a key in it");
    assert!(!p.said.contains(&key));
    let at = g(&n.folder, "rev-parse HEAD");
    let (_, p) = n.start(&[]);
    assert_eq!(p.asked.iter().map(|q| &q[..12]).collect::<Vec<_>>(), ["Do you want ", "How many dol"]);
    assert_eq!(g(&n.folder, "rev-parse HEAD"), at);
}
#[test]
fn a_no_saves_nothing_and_a_test_command_that_cannot_be_used_is_not_written() {
    let n = New::with(&[("a", "1")]);
    assert_eq!(n.start(&[("Keep a history", "n")]).0, None);
    assert!(!n.folder.join(".git").exists());
    let (r, p) = n.start(&[ME[0], ME[1], ("runs your tests", "make && make test")]);
    assert!(r.is_none() && !n.folder.join("factory.json").exists());
    has(&p.said, "plain words");
    assert_eq!(n.start(&[ME[0], ME[1], ("Save it?", "n")]).0, None);
    assert!(git(&n.folder, &["rev-parse", "--verify", "-q", "HEAD"]).is_err());
    let (r, p) = n.start_in(Path::new("/"), &[]);
    assert!(r.is_none());
    has(&p.said, "more than one project");
}
#[test]
fn on_github_signed_in_a_hidden_address_private_unless_told_and_sent_only_after_a_yes() {
    let n = New::with(&[("package.json", "{ \"scripts\": { \"test\": \"x\" } }")]);
    assert!(!n.start(&[("on GitHub too", "y"), ("Make My-bill on GitHub", "n")]).0.unwrap().github);
    assert_eq!((n.hub.asked("repo create").len(), n.hub.there("for-each-ref").unwrap()), (0, String::new()));
    assert_eq!(git(&n.folder, &["log", "-1", "--format=%an %ae"]).unwrap(), "you 42+you@users.noreply.github.com");
    assert!(n.start(&[("on GitHub too", "y")]).0.unwrap().github);
    assert_eq!(n.hub.asked("repo create")[0][2..4], ["My-bill", "--private"]);
    assert_eq!(n.hub.there("rev-parse main").unwrap(), g(&n.folder, "rev-parse HEAD"));
    let (r, p) = n.start(&[]); // and again: it is there, and so is the label
    assert!(r.unwrap().github && !p.said.contains("could not be made"));
    assert_eq!((n.hub.asked("repo create").len(), n.hub.asked("label create").len()), (1, 2));
}
#[test]
fn a_secret_in_the_history_is_named_before_it_goes_out_and_only_factory_json_is_saved_of_yours() {
    let n = New::with(&[("package.json", "{ \"scripts\": { \"test\": \"x\" } }"), (".env", "KEY=1\n")]);
    n.named();
    n.hub.put("signed", "");
    let (r, p) = n.start(&[("on GitHub too", "y")]);
    assert!(!r.unwrap().github);
    has(&p.said, "would go to GitHub:\n  .env");
    assert_eq!(n.hub.asked("repo create").len(), 0);

    let n = New::with(&[("Cargo.toml", "[package]\n")]);
    n.named();
    write(&n.folder.join("half.rs"), "not done\n").unwrap();
    g(&n.folder, "add -A");
    let (_, p) = n.start(&[]);
    assert_eq!(g(&n.folder, "show --format= --name-only HEAD"), "factory.json");
    assert_eq!(g(&n.folder, "status --porcelain"), "A  half.rs");
    has(&p.said, "1 change is not saved");
}
