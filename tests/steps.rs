//! The steps of a build over a real repository, and how an agent is called. A made-up `claude` does for each job what the test
//! says: a shell script, then an answer. It keeps a transcript for each session as the real one does: `--session-id` refuses
//! one that exists, `--resume` one that does not, and the cost it reports is the whole session's.
mod common;
use common::*;
use serde_json::{Value, json};
use std::sync::Once;
use std::time::{Duration, Instant};
use workshop::agent::{Answer, Ask, READ, Shop, WRITE, ask};
use workshop::build::{build, tests, verify};
use workshop::look::base64;
use workshop::purse::spent;
use workshop::scripted::repo_with;
use workshop::serve::Call;
use workshop::util::{Stop, array, s, sleep};

const CLAUDE: &str = r#"#!/bin/sh
W=$1; shift
{ printf '%s\037' "$@"; printf '\036'; } >> "$W/calls"
p= id= from= fork=
while [ $# -gt 0 ]; do
  case $1 in -p) p=$2; shift ;; --session-id) id=$2; shift ;; --resume) from=$2; shift ;; --fork-session) fork=1 ;; --append-system-prompt) shift ;; esac
  shift
done
job=$(printf '%s\n' "$p" | sed -n 's/^## Your [a-z]*: \([a-z]*\).*/\1/p' | tail -1); job=${job:-any}
n=1; while [ -e "$W/did-$job-$n" ]; do n=$((n + 1)); done; : > "$W/did-$job-$n"
T=$CLAUDE_CONFIG_DIR/projects/p; mkdir -p "$T"
[ -z "$from" ] || [ -e "$T/$from.jsonl" ] || { echo 'No conversation found' >&2; exit 1; }
[ -z "$id" ] || [ ! -e "$T/$id.jsonl" ] || { echo 'already in use' >&2; exit 1; }
usd=1; [ -z "$from" ] || usd=$(($(cat "$T/$from.jsonl") + 1))
id=${id:-$from}
say() { printf '%s\n' "$1"; }
result() { say "{\"type\":\"result\",\"subtype\":\"${2:-success}\",\"is_error\":${3:-false},\"session_id\":\"$id\",\"total_cost_usd\":$usd,\"result\":\"${4:-}\",\"structured_output\":$1}"; }
begin() { say '{"type":"system","subtype":"init"}'; echo "$usd" > "$T/$id.jsonl"; }
step=$W/$job-$n.sh; [ -e "$step" ] || step=$W/$job.sh
. "$step"
"#;

struct W {
    d: Dir,
    shop: Shop,
}
/// `steps` are what the made-up claude does: "build" each time, "build-2" the second time.
fn world(files: &[(&str, &str)], steps: &[(&str, &str)]) -> W {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let config = std::env::temp_dir().join(format!("workshop-test-claude-{}", std::process::id()));
        // Every test of the file comes through here before it does anything else.
        unsafe { std::env::set_var("CLAUDE_CONFIG_DIR", config) };
    });
    let d = Dir::new();
    repo_with(&d.at("repo"), files, "start").unwrap();
    d.put("w/claude", CLAUDE);
    d.put("home/board.json", &json!({"cards": {"c1": {"id": "c1", "column": "Building", "limit": 100}}}).to_string());
    let w = W {
        shop: Shop {
            repo: d.at("repo"),
            home: d.at("home"),
            branch: "workshop".into(),
            tries: 3,
            limit: 100.0,
            claude: vec!["/bin/sh".into(), d.at("w/claude").to_str().unwrap().into(), d.at("w").to_str().unwrap().into()],
            total: None,
            agents: d.at("agents.json"),
        },
        d,
    };
    for (job, text) in steps {
        w.does(job, text);
    }
    w
}
const FILES: [(&str, &str); 4] = [
    ("factory.json", r#"{"test": "sh check.sh", "locked": ["check.sh"]}"#),
    ("check.sh", "for t in tests/*.sh; do sh \"$t\" || exit 1; done\n"),
    ("src/a", "one\n"),
    ("tests/old.sh", "grep -q one src/a\n"),
];
const SAVE: &str = "git add -A; git commit -q -m work;";
const TEST: &str = "begin; echo 'grep -q two src/a' > tests/new.sh; git add -A; git commit -q -m tests; result '{\"summary\":\"two\",\"files\":[\"tests/new.sh\"],\"command\":[\"sh\",\"check.sh\"]}'";
const BUILT: &str = "result '{\"summary\":\"built\",\"files\":[],\"tests\":\"ran\"}'";
const CHECKED: &str = "begin; result '{\"passed\":true,\"checks\":[\"ok\"],\"setup\":\"\"}'";
fn builds(what: &str) -> String {
    format!("begin; {}; {BUILT}", what.trim_end_matches([';', ' ']))
}
fn call(payload: Value) -> Call {
    Call { payload, inputs: vec![], from: vec![], stop: Stop::default() }
}
impl W {
    fn does(&self, job: &str, text: &str) {
        self.d.put(&format!("w/{job}.sh"), text);
    }
    fn usual(build: &str) -> W {
        world(&FILES, &[("tests", TEST), ("build", &builds(build)), ("verify", CHECKED)])
    }
    fn task(&self) -> Value {
        json!({"id": "c1", "ask": "Add two", "worktree": self.d.at("repo"), "route": [], "log": [], "sessions": {}, "totals": {}})
    }
    /// All three steps, as the network runs them.
    fn go(&self, task: Value) -> Value {
        let a = tests(&self.shop, call(task)).unwrap().unwrap()["payload"].take();
        let b = build(&self.shop, call(a)).unwrap().unwrap()["payload"].take();
        verify(&self.shop, call(b)).unwrap().unwrap()["payload"].take()
    }
    fn calls(&self) -> Vec<Vec<String>> {
        self.d.read("w/calls").split('\u{1e}').filter(|c| !c.is_empty()).map(|c| c.split('\u{1f}').map(String::from).collect()).collect()
    }
    fn prompts(&self, job: &str) -> Vec<String> {
        self.calls().iter().map(|c| value(c, "-p")).filter(|p| p.contains(&format!("## Your stage: {job}"))).collect()
    }
    fn ask(&self, stall_ms: u64) -> Result<Answer, String> {
        ask(
            &self.shop,
            &Ask { job: "build", prompt: "the task".into(), schema: json!({}), also: None, system: None, tools: READ, effort: "low", stall_ms, cwd: self.d.at("repo"), resume: None },
            &Stop::default(),
        )
    }
}
fn value(args: &[String], flag: &str) -> String {
    args.iter().position(|a| a == flag).and_then(|n| args.get(n + 1)).cloned().unwrap_or_default()
}
fn first_check(t: &Value) -> String {
    array(&t["verified"], "checks").first().map(|c| c.to_string()).unwrap_or_default()
}

#[test]
fn tests_are_written_first_seen_to_fail_and_locked_and_the_build_makes_them_pass() {
    let w = W::usual(&format!("echo two >> src/a; {SAVE}"));
    let t = w.go(w.task());
    assert_eq!((&t["stopped"], &t["route"]), (&Value::Null, &json!(["tests", "build", "verify"])));
    assert_eq!((&t["tests"]["files"], &t["verified"]["passed"], &t["costUsd"]), (&json!(["tests/new.sh"]), &json!(true), &json!(3.0)));
    assert_eq!(t["verified"]["commit"], g(&w.d.at("repo"), "rev-parse HEAD"));
    has(&w.prompts("build")[0], "\"tests/new.sh\"");
    let c = &w.calls()[1];
    has(&value(c, "--append-system-prompt"), "never make a temporary file");
    assert_eq!((value(c, "--permission-mode"), value(c, "--max-budget-usd"), value(c, "--model")), ("dontAsk".into(), "1.5".into(), "sonnet".into()));
    assert!(c.contains(&"Bash(sh check.sh:*)".into()) && !c.iter().any(|a| a.starts_with("Bash(npm")));
}
#[test]
fn a_builder_that_touches_what_judges_it_ends_the_task() {
    for (what, named) in
        [("echo >> tests/new.sh; ", "tests/new.sh"), ("git rm -q tests/old.sh; ", "tests/old.sh"), ("git mv tests/new.sh tests/other.sh; ", "tests/new.sh"), ("echo true > check.sh; ", "check.sh")]
    {
        let w = W::usual(&format!("echo two >> src/a; {what}{SAVE}"));
        let t = w.go(w.task());
        assert_eq!(s(&t, "why"), format!("the builder changed locked tests: {named}"));
        assert!(w.prompts("verify").is_empty()); // no judgement is paid for
    }
    let w = W::usual(&format!("echo two >> src/a; {SAVE} echo >> tests/old.sh")); // not committed, and it counts
    has(s(&w.go(w.task()), "why"), "tests/old.sh");
    let w = W::usual(&format!("echo two >> src/a; echo true > tests/more.sh; {SAVE}")); // one more is fine
    assert_eq!(w.go(w.task())["verified"]["passed"], true);
}
#[test]
fn an_agent_that_changes_factory_json_ends_the_task_whoever_it_is() {
    for files in [&FILES[..], &[("a", "1")]] {
        for (job, sh) in [("tests", "echo '{\"test\":\"true\"}' > factory.json; git add -A; git commit -q -m x"), ("build", "echo '{\"test\":\"true\"}' > factory.json")] {
            let w = world(files, &[(job, &format!("begin; {sh}; result '{{\"summary\":\"s\",\"files\":[\"factory.json\"],\"command\":[\"true\"],\"tests\":\"\"}}'"))]);
            let mut t = w.task();
            let step = if job == "tests" {
                tests(&w.shop, call(t))
            } else {
                t["tests"] = json!({"none": "x"});
                build(&w.shop, call(t))
            };
            let t = step.unwrap().unwrap()["payload"].take();
            assert_eq!((&t["stopped"], s(&t, "why")), (&json!(true), "an agent changed factory.json, which only a person may"));
            assert_eq!(w.calls().len(), 1);
        }
    }
}
#[test]
fn a_build_whose_locked_tests_fail_is_built_again_without_new_tests() {
    let w = W::usual(&format!("echo tow >> src/a; {SAVE}"));
    let first = w.go(w.task());
    has(&first_check(&first), "the locked tests fail");
    w.does("build-2", &builds(&format!("echo two >> src/a; {SAVE}")));
    let second = w.go(first);
    assert_eq!((&second["verified"]["passed"], &second["builds"]), (&json!(true), &json!(2)));
    assert_eq!(w.prompts("tests").len(), 1);
    has(&w.prompts("build")[1], "the locked tests fail");
    // It goes on from its own last session, as a fork, and only its own cost is added.
    let calls = w.calls();
    assert_eq!(value(&calls[2], "--resume"), value(&calls[1], "--session-id"));
    assert!(calls[2].contains(&"--fork-session".into()));
    assert_eq!((&second["costUsd"], spent(&w.shop.home, Some("c1"))), (&json!(4.0), 4.0));
    // Sent back by a review after a passed check: the builder is not told that its checks failed.
    w.does("build-3", &builds(&format!("echo more >> src/a; {SAVE}")));
    let mut sent = second;
    sent["findings"] = json!(["name it better"]);
    w.go(sent);
    let last = &w.prompts("build")[2];
    has(last, "name it better");
    assert!(!last.contains("\"verified\""));
}
fn deletes(what: Value) -> String {
    format!("begin; echo two >> src/a; {SAVE} result '{}'", json!({"summary": "", "files": [], "delete": what, "tests": ""}))
}
#[test]
fn what_a_builder_no_longer_needs_is_deleted_for_it_but_never_a_test_or_by_a_pattern() {
    let with = |extra: &[(&str, &str)], what: Value| {
        let files: Vec<(&str, &str)> = FILES.iter().chain(extra).copied().collect();
        world(&files, &[("tests", TEST), ("build", &deletes(what)), ("verify", CHECKED)])
    };
    let old = [("old/x", "x\n"), ("old/y z", "y\n"), ("src/b", "b\n"), ("src/[ab]", "c\n")];
    let w = with(&old, json!(["./old/", "src/[ab]"]));
    let mut task = w.task();
    task["base"] = json!(g(&w.d.at("repo"), "rev-parse HEAD"));
    let t = w.go(task);
    assert_eq!((&t["verified"]["passed"], &t["deleted"]), (&json!(true), &json!(["old/x", "old/y z", "src/[ab]"])));
    let repo = w.d.at("repo");
    assert_eq!((g(&repo, "ls-files -- old src"), g(&repo, "status --porcelain")), ("src/a\nsrc/b".into(), String::new()));
    assert_eq!(t["commit"], json!(g(&repo, "rev-parse HEAD"))); // what is checked, reviewed and merged is without them

    // One bad name, and nothing goes. The builder is told why.
    for (bad, why) in [
        ("tests/old.sh", "tests/old.sh is a test or locked"),
        ("tests", "is a test or locked"),
        ("check.sh", "check.sh is a test or locked"),
        ("factory.json", "factory.json is a test or locked"),
        ("../w/claude", "is not a path in this project"),
        ("/etc/hosts", "is not a path in this project"),
        (".", "is not a path in this project"),
        ("src/*", "git has no src/*"),
    ] {
        let w = with(&old, json!(["old", bad]));
        let t = w.go(w.task());
        has(&first_check(&t), why);
        assert!(w.d.at("repo/old/x").exists() && w.d.at("w/claude").exists(), "{bad}");
    }
}
#[test]
fn what_an_agent_does_is_kept_in_words_and_nothing_is_running_afterwards() {
    let does = |c: Value| format!("say '{}';", json!({"type": "assistant", "message": {"content": [c]}}));
    let w = W::usual("");
    let file = w.d.at("repo/src/a");
    let acts = [
        does(json!({"type": "text", "text": "I look\nfirst."})),
        does(json!({"type": "thinking", "thinking": "hidden"})),
        does(json!({"type": "tool_use", "name": "Edit", "input": {"file_path": file, "new_string": "the content"}})),
        does(json!({"type": "tool_use", "name": "Bash", "input": {"command": format!("cd {} && npm test", w.d.at("repo").display())}})),
        does(json!({"type": "tool_use", "name": "Bash", "input": {"command": "sed -n 1,9p src/a", "description": "Look at a"}})),
    ];
    w.does("build", &builds(&format!("{} cp \"$W/../home/live/\"*.json \"$W/seen\"; echo two >> src/a; {SAVE}", acts.join(" "))));
    let t = w.go(w.task());
    assert_eq!(t["verified"]["passed"], true);
    let home = w.d.at("home");
    let did = workshop::live::history(&home, "c1");
    let of = |job: &str| did.iter().filter(|l| l["job"] == job).map(|l| (s(l, "kind").to_string(), s(l, "text").to_string())).collect::<Vec<_>>();
    let line = |k: &str, t: &str| (k.to_string(), t.to_string());
    assert_eq!(of("build")[1..], [line("said", "I look first."), line("did", "Change src/a"), line("did", "Run npm test"), line("did", "Look at a"), line("ended", "")]);
    assert_eq!(did.iter().find(|l| l["text"] == "Look at a").unwrap()["full"], "sed -n 1,9p src/a");
    assert!(!of("run-tests").is_empty());
    assert_eq!(did.iter().rfind(|l| l["job"] == "build").unwrap()["usd"], 1.0);
    assert!(!json!(did).to_string().contains("the content"));
    let seen: Value = serde_json::from_str(&std::fs::read_to_string(w.d.at("w/seen")).unwrap()).unwrap();
    assert_eq!((&seen["who"], &seen["job"]), (&json!("c1"), &json!("build"))); // while it ran
    assert!(workshop::live::running(&home).is_empty());
    assert_eq!(workshop::purse::held(&home, None), 0.0);

    // One that says nothing about its cost stays at its cap, and that is told apart.
    let w = W::usual("");
    w.does("any", "begin; exit 3");
    let _ = w.ask(5000);
    let home = w.d.at("home");
    assert!(workshop::purse::held(&home, None) > 0.0 && workshop::purse::held(&home, None) == workshop::purse::spent(&home, None));
    has(&json!(workshop::live::history(&home, "c1")).to_string(), "exited 3");
}

#[test]
fn what_is_not_committed_is_not_built() {
    for (what, why) in
        [("echo two >> src/a".to_string(), "not committed: src/a"), (format!("echo two >> src/a; {SAVE} touch forgotten"), "not committed: forgotten"), ("true".into(), "nothing was committed")]
    {
        let w = W::usual(&what);
        has(&first_check(&w.go(w.task())), why);
    }
    // What the test run itself leaves is not the next builder's doing.
    let w = W::usual("echo tow >> src/a; git commit -q -a -m work");
    w.does("tests", &TEST.replace("'grep", "': > report; grep"));
    let first = w.go(w.task());
    assert_eq!(first["leftovers"], json!(["report"]));
    w.does("build-2", &builds("echo two >> src/a; git commit -q -a -m fix"));
    assert_eq!(w.go(first)["verified"]["passed"], true);
}
#[test]
fn tests_that_prove_nothing_are_sent_back_once_then_the_task_stops() {
    let empty = TEST.replace("grep -q two src/a", "true");
    let w = W::usual(&format!("echo two >> src/a; {SAVE}"));
    w.does("tests-1", &empty);
    assert_eq!(w.go(w.task())["stopped"], Value::Null);
    has(&w.prompts("tests")[1], "pass before the code is written");
    for (bad, why) in [
        (empty, "could not be locked: The new tests pass before"),
        (TEST.replace("git add", "echo two >> src/a; git add"), "not in `files`: src/a"),
        (TEST.replace("git add -A; git commit -q -m tests;", ""), "not committed"),
        (TEST.replace("\"check.sh\"]", "\"-c\",\"exit 1\"]"), "`command` must be sh check.sh"),
    ] {
        let w = W::usual("true");
        w.does("tests", &bad);
        w.does("tests-2", &format!("begin; {}", &bad[bad.find("result").unwrap()..]));
        let t = w.go(w.task());
        has(s(&t, "why"), why);
        assert!(w.prompts("build").is_empty());
    }
    let w = W::usual(&format!("echo two >> src/a; {SAVE}"));
    w.does("tests", "begin; result '{\"summary\":\"only wording\",\"files\":[],\"command\":[]}'");
    let t = w.go(w.task());
    assert_eq!((&t["tests"]["none"], &t["verified"]["passed"]), (&json!("only wording"), &json!(true)));
}
#[test]
fn a_check_that_writes_or_could_not_be_done_did_not_pass() {
    let w = W::usual(&format!("echo two >> src/a; {SAVE}"));
    w.does("verify", &CHECKED.replace("begin;", "begin; echo >> src/a;"));
    let t = w.go(w.task());
    assert_eq!((&t["verified"]["passed"], &t["stopped"]), (&json!(false), &Value::Null));
    has(&t["verified"]["checks"].to_string(), "verify changed src/a");
    let w = W::usual(&format!("echo two >> src/a; {SAVE}"));
    w.does("verify", &CHECKED.replace("\\\"setup\\\":\\\"\\\"", "").replace("\"setup\":\"\"", "\"setup\":\"cc: not found\""));
    let t = w.go(w.task());
    assert_eq!((&t["verified"]["passed"], &t["stopped"]), (&json!(false), &json!(true)));
    has(s(&t, "why"), "setup and not the change: cc: not found");
    // Asked to check it again, nobody writes code: the same commit is judged once more.
    w.does("verify", CHECKED);
    let mut again = t.clone();
    for k in ["stopped", "why"] {
        again.as_object_mut().unwrap().shift_remove(k);
    }
    again["recheck"] = json!(true);
    let after = w.go(again);
    assert_eq!((&after["verified"]["passed"], &after["commit"], &after["builds"], &after["recheck"]), (&json!(true), &t["commit"], &t["builds"], &Value::Null));
}

const DONE: &str = "result '{\"report\":\"done\"}'";
fn plan(tries: &[&str]) -> W {
    let w = world(&[("a", "1")], &[]);
    for (n, t) in tries.iter().enumerate() {
        w.does(&format!("any-{}", n + 1), t);
    }
    w
}
#[test]
fn a_try_that_is_lost_is_resumed_in_its_own_session() {
    for (how, why) in [("begin; exit 3", "exited 3"), ("begin; exec sleep 30", "stalled: no output for")] {
        let w = plan(&[how, &format!("begin; {DONE}")]);
        let r = w.ask(1500).unwrap();
        let c = w.calls();
        assert_eq!((value(&c[0], "--session-id"), value(&c[1], "--resume")), (r.session.clone(), r.session.clone()));
        assert_eq!(value(&c[0], "-p"), "the task");
        assert!(!c[1].contains(&"--fork-session".into()));
        has(&value(&c[1], "-p"), "interrupted");
        has(r.retried.as_deref().unwrap(), why);
        assert_eq!(r.usd, 2.0); // the lost try's part is in it
    }
}
#[test]
fn what_is_lost_twice_or_is_an_error_is_the_end() {
    let w = plan(&["say '{\"type\":\"system\"}'; exit 3", &format!("begin; {DONE}")]); // it kept nothing yet
    w.ask(5000).unwrap();
    let c = w.calls();
    assert_eq!((value(&c[1], "--session-id"), value(&c[1], "-p")), (value(&c[0], "--session-id"), "the task".into()));

    let w = plan(&["begin; exit 3", "begin; exit 3", DONE]);
    has(&w.ask(5000).unwrap_err(), &format!("(session {})", value(&w.calls()[0], "--session-id")));
    assert_eq!(w.calls().len(), 2);
    assert_eq!(spent(&w.shop.home, Some("c1")), 3.0); // nobody knows what they cost, so each counts as its whole cap

    for (act, why) in [
        ("begin; result null error_max_budget_usd true 'over budget'", "error_max_budget_usd: over budget"),
        ("echo 'not signed in' >&2; exit 1", "exited 1 with no result: not signed in"),
        ("begin; result null", "no answer in the shape"),
    ] {
        let w = plan(&[act, DONE]);
        has(&w.ask(5000).unwrap_err(), why);
        assert_eq!(w.calls().len(), 1);
    }
}
#[test]
fn a_silent_one_is_killed_and_one_that_keeps_writing_is_not() {
    let w = plan(&[&format!("begin; echo $$ > \"$W/pid\"; trap '' TERM; {DONE}; while :; do sleep 0.2; done")]);
    assert_eq!(w.ask(600).unwrap().value["report"], "done"); // it had answered before it hung
    sleep(100);
    assert_ne!(unsafe { libc::kill(w.d.read("w/pid").trim().parse().unwrap(), 0) }, 0);

    let w = plan(&[&format!("begin; for i in 1 2 3 4 5 6 7 8 9 10; do say '{{\"type\":\"stream_event\"}}'; sleep 0.2; done; {DONE}")]);
    let from = Instant::now();
    assert_eq!(w.ask(1500).unwrap().value["report"], "done");
    assert!(from.elapsed() > Duration::from_millis(1900));
    // Of two results the last is the answer, also when it comes in pieces.
    let w = plan(&[&format!("begin; {DONE}; printf '{{\"type\":\"result\",\"total_cost_usd\":1,\"structured_output\":{{\"report\":\"\\303'; sleep 0.2; printf '\\251 last\"}}}}\\n'")]);
    assert_eq!(w.ask(5000).unwrap().value["report"], "é last");
}
#[test]
fn a_step_that_only_reads_is_held_to_it_and_a_free_agent_needs_no_money_and_no_session_of_another() {
    let w = plan(&[&format!("begin; {DONE}"), &format!("printf '%s' \"$ANTHROPIC_BASE_URL\" > \"$W/at\"; begin; usd=9; {DONE}")]);
    w.ask(5000).unwrap();
    let c = &w.calls()[0];
    assert_eq!(value(c, "--tools"), "Read,Grep,Glob,Bash");
    has(&value(c, "--settings"), "read-only");
    workshop::models::choose(&w.shop.home, "build", "ollama:qwen3", &w.shop.agents).unwrap();
    let shop = Shop { total: Some(0.0), ..w.shop.clone() };
    let theirs = value(c, "--session-id");
    let a = ask(
        &shop,
        &Ask { job: "build", prompt: "the task".into(), schema: json!({}), also: None, system: None, tools: WRITE, effort: "low", stall_ms: 5000, cwd: w.d.at("repo"), resume: Some((theirs, 1.0)) },
        &Stop::default(),
    )
    .unwrap();
    assert_eq!((a.usd, a.total, spent(&w.shop.home, None)), (0.0, 0.0, 1.0));
    let c = &w.calls()[1];
    assert_eq!((value(c, "--resume"), value(c, "--model"), w.d.read("w/at")), (String::new(), "qwen3".into(), "http://127.0.0.1:11434".into()));
}

/// A port that nobody uses now.
fn port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}
fn busy(port: u16) -> bool {
    std::net::TcpStream::connect(("127.0.0.1", port)).is_ok()
}
/// A project whose app is a folder of pages. It needs python3, and Chrome or one of its kind.
fn with_pages(start: &str, port: u16, look: Value, build: &str) -> W {
    let own = json!({"test": "sh check.sh", "locked": ["check.sh"], "page": {"start": start, "url": format!("http://127.0.0.1:{port}"), "look": look}}).to_string();
    let mut files = FILES.to_vec();
    files[0].1 = &own;
    files.push(("good.html", "<!doctype html><meta name=viewport content='width=device-width'><title>Good</title><script>alert('hello')</script><h1>All is well</h1>"));
    files.push((
        "bad.html",
        "<!doctype html><title>Bad</title><div style='width:900px;height:3000px'>wide</div><script src='gone.js'></script><script>console.error('no', 'luck'); nothing.here</script>",
    ));
    world(&files, &[("tests", TEST), ("build", &builds(build)), ("verify", CHECKED)])
}

#[test]
fn pages_are_looked_at_and_shown_to_the_check_and_what_goes_wrong_in_them_is_told() {
    let port = port();
    let w = with_pages(&format!("python3 -m http.server {port}"), port, json!(["/good.html", "/bad.html", "/none"]), &format!("echo two >> src/a; {SAVE}"));
    let t = w.go(w.task());
    assert_eq!((&t["verified"]["passed"], &t["route"], &t["look"]["commit"]), (&json!(true), &json!(["tests", "build", "look", "verify"]), &t["commit"]), "{t}");
    let pages = array(&t["look"], "pages");
    let of = |n: usize| {
        (s(&pages[n], "path"), s(&pages[n], "on"), pages[n]["status"].as_i64().unwrap(), array(&pages[n], "errors").len(), pages[n]["wide"] == true, pages[n]["cut"] == true, pages[n]["slow"] == true)
    };
    // A page that asks something does not hold it up.
    assert_eq!((of(0), of(1)), (("/good.html", "phone", 200, 0, false, false, false), ("/good.html", "desktop", 200, 0, false, false, false)));
    assert_eq!((of(2), of(3)), (("/bad.html", "phone", 200, 3, true, true, false), ("/bad.html", "desktop", 200, 3, false, true, false)), "{pages:?}");
    assert_eq!((of(4).2, pages.len()), (404, 6));
    let errors = pages[2]["errors"].to_string();
    for part in ["no luck", "gone.js", "nothing is not defined"] {
        has(&errors, part);
    }
    for (n, width) in [(0, 390u32), (1, 1280)] {
        let png = std::fs::read(s(&pages[n], "file")).unwrap();
        assert_eq!((&png[1..4], u32::from_be_bytes(png[16..20].try_into().unwrap())), (&b"PNG"[..], width));
    }
    // The check gets to read them, and nobody else is told of them.
    let looks = w.d.at("home/looks/c1");
    let calls = w.calls();
    assert_eq!(value(&calls[2], "--add-dir"), looks.to_str().unwrap());
    has(&w.prompts("verify")[0], "/bad.html");
    assert!(calls[..2].iter().all(|c| value(c, "--add-dir").is_empty()));
    // Nothing is left of the app or the browser.
    assert!(!busy(port));
    let left: Vec<_> = std::fs::read_dir(w.d.at("home")).unwrap().flatten().map(|f| f.file_name().into_string().unwrap()).filter(|f| f.starts_with("chrome-")).collect();
    assert!(left.is_empty(), "{left:?}");
    // Built again, the last look is of another commit: it is gone, and the builder is not shown it.
    let again = build(&w.shop, call(t)).unwrap().unwrap()["payload"].take();
    assert_eq!((&again["look"], w.prompts("build")[1].contains("/bad.html")), (&Value::Null, false));
}
#[test]
fn an_app_that_does_not_start_is_built_again_and_what_is_not_its_fault_asks_a_person() {
    let two = format!("echo two >> src/a; {SAVE}");
    let free = port();
    let t = with_pages("sh src/start.sh", free, json!(["/"]), &format!("echo 'echo broken inside >&2; exit 3' > src/start.sh; {two}")).go_unpaid();
    assert_eq!((&t["verified"]["passed"], &t["stopped"]), (&json!(false), &Value::Null));
    has(&first_check(&t), "the app does not start");
    has(&first_check(&t), "broken inside");

    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let there = taken.local_addr().unwrap().port();
    let t = with_pages("sh src/start.sh", there, json!(["/"]), &two).go_unpaid();
    has(s(&t, "why"), "setup and not the change: its pages could not be looked at: something else already answers");
    let t = with_pages("no-such-program-here", free, json!(["/"]), &two).go_unpaid();
    has(s(&t, "why"), "setup and not the change: the app could not be started: no-such-program-here is not installed");
}
#[test]
fn what_starting_the_app_rewrites_is_put_back() {
    let port = port();
    let start = "echo changed > good.html; exec python3 -m http.server";
    let w = with_pages("sh src/start.sh", port, json!(["/bad.html"]), &format!("echo '{start} '$PORT_HERE > src/start.sh; echo two >> src/a; {SAVE}").replace("$PORT_HERE", &port.to_string()));
    let t = w.go(w.task());
    assert_eq!(t["verified"]["passed"], true, "{t}");
    assert_eq!(g(&w.d.at("repo"), "status --porcelain"), "");
}
impl W {
    /// As `go`, for a change that no check is paid for.
    fn go_unpaid(&self) -> Value {
        let t = self.go(self.task());
        assert!(self.prompts("verify").is_empty());
        t
    }
}
#[test]
fn a_picture_comes_out_of_text_as_it_went_in() {
    for (text, bytes) in [("", &b""[..]), ("TQ==", b"M"), ("TWE=", b"Ma"), ("TWFu", b"Man"), ("+/8A", &[251, 255, 0])] {
        assert_eq!(base64(text), bytes);
    }
}
