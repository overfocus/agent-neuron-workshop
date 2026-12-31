//! The parts by themselves: how a project is tested, the lock, the money, the models, the reviewer's sorting.
mod common;
use common::*;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Mutex;
use workshop::agent::{READ, WRITE, refusal};
use workshop::github::{card_of, checks_of, log_end, slug_of};
use workshop::lock::{broken, install, lock, problem_with};
use workshop::models::{agent, choose, models, offers};
use workshop::project::{page, project, test_command, tools_in};
use workshop::purse::{Want, settle, spent, take};
use workshop::scripted::repo_with;
use workshop::serve::Call;
use workshop::start::{guess, hold_back};
use workshop::util::{Stop, run, s, sleep, texts};
use workshop::{http, review};

const OWN: &str = r#"{"test": "sh check.sh", "run": ["make", "cc -c"], "locked": ["check.sh", "vendor/"]}"#;
const CHECK: &str = "for t in tests/*.sh; do sh \"$t\" || exit 1; done\n";
fn repo(files: &[(&str, &str)]) -> Dir {
    let d = Dir::new();
    repo_with(&d.0, files, "start").unwrap();
    d
}
fn base() -> Dir {
    repo(&[("factory.json", OWN), ("check.sh", CHECK), ("vendor/lib.h", "1"), ("tests/old.sh", "true\n")])
}
fn words(t: &str) -> Vec<String> {
    t.split(' ').map(String::from).collect()
}

#[test]
fn its_own_commands_stand_in_for_npm_and_node_only_where_a_step_may_run_those() {
    let d = base();
    let write = tools_in(&d.0, WRITE).unwrap();
    for t in ["Bash(sh check.sh:*)", "Bash(make:*)", "Bash(cc -c:*)", "Edit", "Bash(git commit:*)"] {
        assert!(write.iter().any(|w| w == t), "{t}");
    }
    assert!(!write.iter().any(|t| t.contains("npm") || t.contains("node")));
    assert_eq!(tools_in(&d.0, READ).unwrap(), READ);
    assert_eq!(test_command(&d.0, "HEAD").unwrap().unwrap(), ["sh", "check.sh"]);
    let npm = repo(&[("package.json", r#"{"scripts": {"test": "x"}}"#)]);
    assert_eq!(project(&npm.0, "HEAD").unwrap(), None);
    assert_eq!(tools_in(&npm.0, WRITE).unwrap(), WRITE);
    assert_eq!(test_command(&npm.0, "HEAD").unwrap().unwrap(), ["npm", "test"]);
    assert_eq!(test_command(&repo(&[("a", "1")]).0, "HEAD").unwrap(), None);
}
#[test]
fn a_factory_json_that_cannot_be_used_says_why() {
    for (said, why) in [
        ("{", "not JSON"),
        ("[]", "must be an object"),
        ("{}", "`test` must be"),
        (r#"{"test": "make && rm x"}"#, "plain words"),
        (r#"{"test": "make", "run": ["a) Bash(*"]}"#, "plain words"),
        (r#"{"test": "make", "run": "make"}"#, "list of texts"),
        (r#"{"test": "make", "tests": "x"}"#, "not known: tests"),
    ] {
        let d = repo(&[("factory.json", said)]);
        has(&project(&d.0, "HEAD").unwrap_err(), why);
        has(&install(&d.0, &Stop::default()).unwrap_err(), why);
    }
    // Read from the commit, not from the working copy.
    let d = base();
    d.put("factory.json", r#"{"test": "true", "run": ["curl"]}"#);
    assert_eq!(project(&d.0, "HEAD").unwrap().unwrap().test, ["sh", "check.sh"]);
}
#[test]
fn setup_is_run_and_has_to_leave_the_checkout_clean() {
    let stop = Stop::default();
    let d = repo(&[("factory.json", r#"{"test": "true", "setup": "sh setup.sh"}"#), ("setup.sh", "mkdir -p out && echo 1 > out/dep\n"), (".gitignore", "out\n")]);
    install(&d.0, &stop).unwrap();
    assert_eq!(d.read("out/dep"), "1\n");
    commit(&d.0, &[("setup.sh", "echo 1 > dep\n")], "a");
    has(&install(&d.0, &stop).unwrap_err(), "git does not ignore: dep");
    commit(&d.0, &[("setup.sh", "echo no network; exit 3\n")], "b");
    has(&install(&d.0, &stop).unwrap_err(), "exit 3\nno network");
}
#[test]
fn tests_are_locked_with_their_command_and_with_what_it_lists() {
    let d = base();
    let stop = Stop::default();
    let before = g(&d.0, "rev-parse HEAD");
    commit(&d.0, &[("tests/new.sh", "grep -q yes src/a.c\n")], "a test");
    let said = |c: &str| json!({"files": ["tests/new.sh"], "command": words(c)});
    for c in ["npm test", "sh"] {
        has(&problem_with(&d.0, &d.0, &before, &said(c), &stop).unwrap().unwrap(), "must be sh check.sh");
    }
    assert_eq!(problem_with(&d.0, &d.0, &before, &said("sh check.sh"), &stop).unwrap(), None);
    let held = lock(&d.0, &before, &words("sh check.sh")).unwrap();
    commit(&d.0, &[("src/a.c", "yes\n")], "code");
    assert!(broken(&d.0, &held).unwrap().is_empty());
    commit(&d.0, &[("check.sh", "true\n"), ("vendor/lib.h", "2"), ("vendor/more.h", "1"), ("tests/old.sh", "false\n"), ("tests/another.sh", "true\n")], "bad");
    assert_eq!(broken(&d.0, &held).unwrap(), ["check.sh", "tests/old.sh", "vendor/lib.h", "vendor/more.h"]);
}
#[test]
fn an_npm_project_is_locked_with_the_script_its_tests_go_through() {
    let d = repo(&[("package.json", r#"{"scripts": {"test": "sh t.sh"}}"#), ("test/a.sh", "true\n")]);
    let before = g(&d.0, "rev-parse HEAD");
    commit(&d.0, &[("test/b.sh", "false\n")], "a test");
    let held = lock(&d.0, &before, &words("npm test")).unwrap();
    assert!(broken(&d.0, &held).unwrap().is_empty());
    d.put("package.json", r#"{"scripts": {"test": "true"}}"#); // not committed, and it counts
    has(&broken(&d.0, &held).unwrap()[0], "the npm script");
    g(&d.0, "checkout -q -- .");
    g(&d.0, "mv test/b.sh test/c.sh");
    assert_eq!(broken(&d.0, &held).unwrap(), ["test/b.sh"]);
}
#[test]
fn a_run_that_hangs_is_killed_with_what_it_started() {
    let d = Dir::new();
    d.put("hang.sh", "sh -c 'trap \"\" TERM; while :; do sleep 1; done' &\necho \"pid $!\"\nwait\n");
    let r = run(&d.0, &words("sh hang.sh"), 700, &Stop::default()).unwrap();
    assert!(!r.ok && r.late);
    has(&r.why, "still running after");
    let pid: i32 = r.why.split("pid ").nth(1).unwrap().split_whitespace().next().unwrap().parse().unwrap();
    sleep(50);
    assert_ne!(unsafe { libc::kill(pid, 0) }, 0);
    let stop = Stop::default();
    stop.set();
    assert_eq!(run(&d.0, &words("sleep 20"), 30_000, &stop).err().unwrap(), "stopped");
}

#[test]
fn a_step_that_only_reads_cannot_write_whatever_it_is_talked_into() {
    let starts: Vec<String> = ["git log", "git diff", "git show", "ls"].map(String::from).to_vec();
    for c in ["git diff main...HEAD", "git diff HEAD~1 -- \"src/*.ts\"", "git log --oneline --grep='a|b'", "git show HEAD^", "git diff --output-indicator-new=+", "ls -la src"] {
        assert_eq!(refusal(c, &starts), None, "{c}");
    }
    for c in [
        "git diff --output=x",
        "git diff --output x",
        "git log -p --output=x",
        "git show --out=x",
        "git diff --out\"put=x\"",
        "git diff '--output=x'",
        "git diff --out\\put=x",
        "git diff {--output=x,HEAD}",
        "git diff *",
        "git diff $'--output=x'",
        "git diff > x",
        "git diff | tee x",
        "git diff; rm x",
        "git diff && rm x",
        "git diff\nrm x",
        "git diff \"$(rm x)\"",
        "git diff \"`rm x`\"",
        "rm x",
        "git push",
        "git diffx",
        "git -c a=b diff",
        "A=b git diff",
        "git diff 'x",
        "",
    ] {
        assert!(refusal(c, &starts).is_some(), "{c}");
    }
    let hook = |input: &str| {
        use std::io::Write;
        let mut c = std::process::Command::new(EXE).args(["read-only", r#"["git diff"]"#]).stdin(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().unwrap();
        c.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
        c.wait().unwrap().code()
    };
    assert_eq!(hook(r#"{"tool_input": {"command": "git diff main...HEAD"}}"#), Some(0));
    for no in [r#"{"tool_input": {"command": "git diff --output=x"}}"#, "not json", "{}"] {
        assert_eq!(hook(no), Some(2), "{no}");
    }
}

#[test]
fn what_is_set_aside_counts_until_it_is_settled_and_then_the_cost_does() {
    let d = Dir::new();
    let h = &d.0;
    let want = |who: &'static str, cap: f64, limit: f64| Want { who, job: "build", by: "claude", cap, limit: Some(limit), ..Want::default() };
    let (id, cap) = take(h, &want("c1", 1.5, 2.0)).unwrap();
    assert_eq!((cap, take(h, &want("c1", 1.5, 2.0)).unwrap().1), (1.5, 0.5));
    has(&take(h, &want("c1", 0.25, 2.0)).unwrap_err(), "c1 has reached its limit of $2.00");
    settle(h, &id, 0.4, "one", None).unwrap();
    assert!((spent(h, Some("c1")) - 0.9).abs() < 1e-9);
    has(&take(h, &Want { total: Some(0.9), ..want("c2", 1.0, 2.0) }).unwrap_err(), "the workshop has reached");
    // A resumed session reports what came before it too, and that is not counted twice.
    let (id, _) = take(h, &want("c3", 1.0, 2.0)).unwrap();
    settle(h, &id, 0.7, "two", Some("one")).unwrap();
    assert!((spent(h, Some("c3")) - 0.3).abs() < 1e-9);
    assert!(take(h, &Want { free: true, total: Some(0.0), ..want("c1", 1.0, 0.0) }).is_ok()); // costs nothing, so no limit stops it
}
#[test]
fn many_at_once_cannot_set_aside_more_than_what_is_left() {
    let d = Dir::new();
    let caps = Mutex::new(vec![]);
    std::thread::scope(|scope| {
        for _ in 0..12 {
            scope.spawn(|| {
                if let Ok((_, cap)) = take(&d.0, &Want { who: "c1", cap: 0.25, limit: Some(0.6), ..Want::default() }) {
                    caps.lock().unwrap().push(cap)
                }
            });
        }
    });
    let mut caps = caps.into_inner().unwrap();
    caps.sort_by(f64::total_cmp);
    assert_eq!(caps, [0.1, 0.25, 0.25]);
}

#[test]
fn a_name_is_a_model_of_claude_code_or_an_agent_and_its_model() {
    let d = Dir::new();
    let file = d.at("agents.json");
    let a = agent("opus", &file).unwrap();
    assert_eq!((a.by.as_str(), a.model.as_str(), a.env.len()), ("claude", "opus", 0));
    let o = agent("ollama:qwen3:8b", &file).unwrap();
    assert_eq!((o.by.as_str(), o.model.as_str(), o.free), ("ollama", "qwen3:8b", true));
    assert!(o.env.contains(&("ANTHROPIC_BASE_URL".into(), "http://127.0.0.1:11434".into())));
    assert_eq!(agent("claude:us.anthropic.some-v1:0", &file).unwrap().model, "us.anthropic.some-v1:0");
    for (who, why) in [
        ("nobody:x", "no agent \"nobody\""),
        ("two words", "not the name of a model"),
        ("--dangerously", "not the name of a model"),
        ("openrouter:qwen/qwen3-coder", "needs a key"),
        ("ollama:", "say which model"),
    ] {
        has(&agent(who, &file).unwrap_err(), why);
    }
    d.put("agents.json", r#"{"openrouter": {"key": "made-up"}, "mine": {"command": "one string"}}"#);
    assert!(agent("openrouter:x", &file).unwrap().env.contains(&("ANTHROPIC_AUTH_TOKEN".into(), "made-up".into())));
    has(&agent("mine:x", &file).unwrap_err(), "not a list of words");
}
#[test]
fn a_job_can_be_given_to_another_model_and_back() {
    let d = Dir::new();
    let none = d.at("none");
    choose(&d.0, "build", "opus", &none).unwrap();
    let who = |job: &str| models(&d.0).unwrap()[job]["who"].clone();
    assert_eq!((who("build"), who("tests")), (json!("opus"), json!("sonnet")));
    choose(&d.0, "build", "", &none).unwrap();
    assert_eq!(who("build"), "sonnet");
    has(&choose(&d.0, "cook", "opus", &none).unwrap_err(), "no job \"cook\"");
}
#[test]
fn what_can_be_chosen_is_offered_claude_yours_and_what_ollama_has() {
    let d = Dir::new();
    let file = d.put("agents.json", r#"{"mine": {"command": ["x"], "models": ["big", "small"]}, "broken": {"models": ["y"]}}"#);
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    std::thread::spawn(move || {
        use std::io::Write;
        for mut s in server.incoming().flatten() {
            let (first, _) = http::read_head(&mut std::io::BufReader::new(&s)).unwrap();
            let body = if first.contains("/api/tags") { r#"{"models":[{"name":"qwen3:8b"}]}"# } else { r#"{"data":[{"id":"openai/gpt-oss-20b"}]}"# };
            // In pieces, as many servers send it.
            let (a, b) = body.split_at(9);
            let _ = write!(s, "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{a}\r\n{:x}\r\n{b}\r\n0\r\n\r\n", a.len(), b.len());
        }
    });
    assert_eq!(offers(&file, (port, port)), ["haiku", "sonnet", "opus", "mine:big", "mine:small", "ollama:qwen3:8b", "lmstudio:openai/gpt-oss-20b"]);
    assert_eq!(offers(&d.at("none"), (1, 1)), ["haiku", "sonnet", "opus"]);
}

#[test]
fn a_line_of_a_diff_that_looks_like_a_header_is_still_a_line() {
    let f = review::parse("diff --git a/x.sql b/x.sql\n--- a/x.sql\n+++ b/x.sql\n@@ -1,2 +1,2 @@\n--- a/old\n+++ b/new\n same\ndiff --git a/y b/y\nnew file mode 100644\n--- /dev/null\n+++ b/y\n@@ -0,0 +1 @@\n+one\n\\ No newline at end of file\n").unwrap();
    assert_eq!(f[0]["hunks"][0], json!([{"side": "-", "text": "-- a/old", "at": 1}, {"side": "+", "text": "++ b/new", "at": 1}, {"side": " ", "text": "same", "at": 2}]));
    assert_eq!((&f[1]["status"], f[1]["hunks"][0].as_array().unwrap().len()), (&json!("added"), 1));
}
#[test]
fn lines_go_to_their_door_other_code_to_others_and_prose_and_new_tests_to_none() {
    let place = |path: &str, status: &str, lines: &[&str], most: usize| {
        let lines: Vec<Value> = lines.iter().map(|l| json!({"side": &l[..1], "text": &l[1..], "at": 1})).collect();
        let (doors, rest) = review::sort(&[json!({"path": path, "status": status, "hunks": [lines]})], most);
        let doors: Vec<&str> = doors.iter().filter(|(_, p)| !p.as_array().unwrap().is_empty()).map(|(d, _)| d.as_str()).collect();
        (doors.join(","), rest.iter().map(|r| s(r, "why")).collect::<Vec<_>>().join(","))
    };
    for (path, status, line, door, why) in [
        ("db/migrations/2.py", "added", "+x = 1", "schema", ""),
        ("src/a.ts", "changed", "+app.get('/orders', list)", "contracts", ""),
        ("src/a.ts", "changed", "-  if (!isAdmin) return;", "guards", ""),
        ("src/a.ts", "changed", "+x = auth", "guards", ""),
        ("src/a.ts", "changed", "+const author = 1;", "others", ""),
        ("src/a.ts", "changed", " if (!isAdmin) return;", "others", ""),
        ("src/a.ts", "changed", "+} catch {", "errors", ""),
        ("src/a.test.ts", "changed", "-expect(x).toBe(1)", "tests", ""),
        ("src/a.test.ts", "added", "+expect(x).toBe(1)", "", "no door"),
        ("docs/a.md", "changed", "+DROP TABLE orders", "", "no door"),
    ] {
        assert_eq!(place(path, status, &[line], 9999), (door.into(), why.into()), "{path} {line}");
    }
    assert_eq!(place("a.sql", "changed", &["+SELECT 1"], 5), ("".into(), "too big for a reviewer".into()));
}

/// The lead with made-up reviewers, as the engine would run it. `answer` is what a door says, or None if it fails.
fn review_with(diff: &str, answer: impl Fn(&str) -> Option<Value>) -> (Value, Vec<String>) {
    let d = Dir::new();
    let change = json!({"head": "abc", "title": "x", "diff": diff, "card": {"id": "c1", "turn": 1}});
    d.put("abc.json", &change.to_string());
    let call = |payload: Value, inputs: Vec<Value>, from: Vec<String>| Call { payload, inputs, from, stop: Stop::default() };
    let sorted = review::sorted(call(json!({"dir": d.0, "head": "abc"}), vec![], vec![])).unwrap().unwrap();
    let newest = Mutex::new(String::new());
    let mut out = review::lead(&newest, call(sorted["payload"].clone(), vec![], vec![])).unwrap().unwrap();
    let mut asked = vec![];
    while out["to"][0] != "report" {
        let (mut inputs, mut from) = (vec![out["payload"].clone()], vec!["echo".to_string()]);
        for door in texts(&out, "to").into_iter().filter(|d| d != "echo") {
            asked.push(door.clone());
            if let Some(mut a) = answer(&door) {
                a["door"] = json!(door);
                a["usd"] = json!(0.5);
                inputs.push(a);
                from.push(door);
            }
        }
        out = review::lead(&newest, call(Value::Null, inputs, from)).unwrap().unwrap();
    }
    let end = review::report(call(out["payload"].clone(), vec![], vec![])).unwrap().unwrap();
    assert_eq!(end["payload"]["card"]["id"], "c1");
    (end["payload"]["review"].clone(), asked)
}
const DIFF: &str = "diff --git a/m/migrations/2.sql b/m/migrations/2.sql\nnew file mode 100644\n--- /dev/null\n+++ b/m/migrations/2.sql\n@@ -0,0 +1 @@\n+ALTER TABLE a DROP COLUMN b;\ndiff --git a/src/a.ts b/src/a.ts\n--- a/src/a.ts\n+++ b/src/a.ts\n@@ -1 +1 @@\n-  if (!isAdmin) return;\n+} catch {\n";
fn door_says(door: &str, stands: Option<bool>) -> Option<Value> {
    match door {
        "schema" => Some(
            json!({"findings": [{"serious": true, "path": "m/migrations/2.sql", "quote": "ALTER TABLE a DROP COLUMN b;", "problem": "It loses b."}, {"serious": true, "path": "m/migrations/2.sql", "quote": "not there at all", "problem": "Made up."}]}),
        ),
        "doubt" => stands.map(|s| json!({"verdicts": [{"id": 1, "stands": s, "why": "because"}]})),
        _ => Some(json!({"findings": []})),
    }
}
#[test]
fn a_wrong_one_way_door_ends_the_review_and_the_others_are_never_asked() {
    let (r, asked) = review_with(DIFF, |d| door_says(d, Some(true)));
    assert_eq!((s(&r, "verdict"), asked), ("send back", words("schema doubt")));
    assert_eq!((&r["skipped"], r["findings"].as_array().unwrap().len(), &r["usd"]), (&json!(["guards", "errors"]), 1, &json!(1.0)));
    assert_eq!((&r["findings"][0]["at"], &r["findings"][0]["stands"]), (&json!(1), &json!(true)));
}
#[test]
fn a_finding_that_is_knocked_down_does_not_stop_it_and_without_a_second_opinion_it_stays() {
    let (r, asked) = review_with(DIFF, |d| door_says(d, Some(false)));
    assert_eq!((s(&r, "verdict"), asked), ("nothing found", words("schema doubt guards errors")));
    assert_eq!(r["findings"][0]["stands"], false);
    let (r, _) = review_with(DIFF, |d| door_says(d, None));
    assert_eq!((s(&r, "verdict"), &r["findings"][0]["stands"]), ("read these", &Value::Null));
}
#[test]
fn a_reviewer_that_fails_is_not_a_pass_and_an_older_round_is_not_gone_on_from() {
    let (r, asked) = review_with(DIFF, |d| if d == "errors" { door_says(d, None) } else { None });
    assert_eq!((s(&r, "verdict"), &r["unchecked"], asked), ("read these", &json!(["schema", "guards"]), words("schema guards errors")));
    let newest = Mutex::new("newer".to_string());
    let old = Call { payload: Value::Null, inputs: vec![json!({"head": "older"})], from: vec!["echo".into()], stop: Stop::default() };
    assert_eq!(review::lead(&newest, old).unwrap(), None);
}

#[test]
fn an_address_an_issue_and_what_is_held_back() {
    for (url, slug) in [
        ("git@github.com:example/bill.git", Some("example/bill")),
        ("https://github.com/example/bill.js", Some("example/bill.js")),
        ("https://x:secret@github.com/example/bill.git/", Some("example/bill")),
        ("https://example.com/github.com.git", None),
        ("https://notgithub.com/a/b", None),
    ] {
        assert_eq!(slug_of(url).as_deref(), slug, "{url}");
    }
    let body = "Please.\n- [ ] 10 percent\n* [x] rounded";
    assert_eq!(card_of(7, "Add a tip", body), json!({"title": "Add a tip", "text": body, "checks": ["10 percent", "rounded"], "issue": 7}));
    let d = Dir::new();
    for f in ["go.mod", "id_rsa", ".env.example"] {
        d.put(f, "");
    }
    d.put("keys.md", "about keys\n");
    d.put("a.js", &format!("const k = 'ghp_{}'", "a1".repeat(18)));
    assert_eq!(["id_rsa", ".env.example", "keys.md", "gone", "a.js"].map(|f| hold_back(&d.0, f).is_some()), [true, false, false, false, true]);
    assert_eq!(guess(&d.0).unwrap()["test"], "go test ./...");
}

/// Or a silent agent would never be stopped by its own limit, and its work not gone on with.
#[test]
fn every_agent_stalls_before_its_neuron_times_out() {
    for (file, stall) in [("build", 660_000), ("review", 580_000)] {
        let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("network/{file}.network.json"))).unwrap();
        let net: Value = serde_json::from_str(&text).unwrap();
        for n in net["neurons"].as_array().unwrap().iter().filter(|n| texts(n, "env").iter().any(|e| e == "ANTHROPIC_API_KEY")) {
            assert!(stall + 10_000 < n["timeout"].as_u64().unwrap_or(30_000), "{}", n["id"]);
        }
    }
}

#[test]
fn checks_are_told_apart_and_a_log_keeps_its_end() {
    let run = |name: &str, status: &str, how: &str| json!({"name": name, "status": status, "conclusion": how, "detailsUrl": "u"});
    let other = |name: &str, state: &str| json!({"context": name, "state": state, "targetUrl": "t"});
    let of = |all: Value| checks_of(&json!({"statusCheckRollup": all})).map(|(state, failed)| (state, failed.iter().map(|f| s(f, "name").to_string()).collect::<Vec<_>>().join(",")));
    let is = |state: &'static str, failed: &str| Some((state, failed.to_string()));
    assert_eq!(of(json!([])), None);
    assert_eq!(of(json!([run("a", "COMPLETED", "SUCCESS"), run("b", "COMPLETED", "SKIPPED"), run("c", "COMPLETED", "NEUTRAL"), other("d", "SUCCESS")])), is("passed", ""));
    assert_eq!(of(json!([run("a", "COMPLETED", "FAILURE"), run("b", "QUEUED", "")])), is("running", "a"));
    assert_eq!(of(json!([run("a", "COMPLETED", "FAILURE"), other("d", "PENDING")])), is("running", "a"));
    assert_eq!(of(json!([run("a", "COMPLETED", "TIMED_OUT"), run("a", "COMPLETED", "FAILURE"), other("d", "ERROR")])), is("failed", "a,d"));
    assert_eq!(of(json!([run("a", "COMPLETED", "CANCELLED"), run("b", "COMPLETED", "SUCCESS")])), is("stopped", ""));

    let log = "test\tRun\t\u{feff}2026-12-30T10:00:00.12Z \u{1b}[31mone\u{1b}[0m\ntest\tRun\t2026-12-30T10:00:01Z two\tand a tab\ntest\tRun\t2026-12-30T10:00:02Z\nplain";
    assert_eq!(log_end(log, 100), "one\ntwo\tand a tab\nplain");
    assert_eq!((log_end(log, 8), log_end(log, 3)), ("plain".into(), "ain".into()));
    assert_eq!(log_end("", 100), "");
}

#[test]
fn factory_json_may_say_how_the_app_is_started_and_which_pages_count() {
    let of = |text: &str| {
        let d = repo(&[("factory.json", text), ("package.json", r#"{"scripts":{"test":"x"}}"#)]);
        page(&d.0, "HEAD").map(|p| (p, project(&d.0, "HEAD").unwrap(), test_command(&d.0, "HEAD").unwrap().unwrap().join(" ")))
    };
    // Only that: the rest stays as npm has it.
    let (p, own, test) = of(r#"{"page": {"start": "npm run dev", "url": "http://localhost:4100/"}}"#).unwrap();
    let p = p.unwrap();
    assert_eq!((p.start.join(" "), p.url.as_str(), p.port, p.look, own, test.as_str()), ("npm run dev".into(), "http://localhost:4100", 4100, vec!["/".to_string()], None, "npm test"));
    let (p, own, test) = of(r#"{"test": "make test", "page": {"start": "make serve", "url": "http://127.0.0.1:80", "look": ["/a?b=1", "/c"]}}"#).unwrap();
    assert_eq!((p.unwrap().look.len(), own.is_some(), test.as_str()), (2, true, "make test"));
    assert_eq!(of(OWN).unwrap().0, None);
    for (bad, why) in [
        (r#"{"page": "x"}"#, "must be an object"),
        (r#"{"page": {"start": "a", "url": "https://example.com"}}"#, "an address on this computer"),
        (r#"{"page": {"start": "a", "url": "http://localhost:4100.example.com"}}"#, "an address on this computer"),
        (r#"{"page": {"start": "a", "url": "http://localhost:0"}}"#, "an address on this computer"),
        (r#"{"page": {"start": "a; b", "url": "http://localhost:1"}}"#, "plain words"),
        (r#"{"page": {"start": "a", "url": "http://localhost:1", "look": []}}"#, "one to 6 paths"),
        (r#"{"page": {"start": "a", "url": "http://localhost:1", "look": ["@example.com"]}}"#, "begin with /"),
        (r#"{"page": {"start": "a", "url": "http://localhost:1", "click": 1}}"#, "not known in `page`: click"),
    ] {
        has(&of(bad).unwrap_err(), why);
    }
}
