//! The whole workshop on made-up projects: the engine, every network, git and the project's own tests are real. Only the model
//! is scripted.
mod common;
use common::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::process::Command;
use workshop::http;
use workshop::scripted::{repo_with, scripted, until};
use workshop::server::Page;
use workshop::util::{git, s};
use workshop::workshop::{Options, Workshop};

#[test]
fn from_an_idea_to_merged_code_one_card_is_sent_back_one_gets_stuck_and_main_is_not_touched() {
    let o = Open::new();
    let before = g(&o.repo, "rev-parse main");
    o.w.idea("Let friends split a bill");
    o.gets("i1", "Asking");
    o.press("i1", "option0");
    until(10_000, || (o.w.cards().len() == 3).then_some(())).unwrap();
    for id in ["c2", "c3", "c4"] {
        o.w.go(id, "ready");
    }
    o.gets("c2", "Approve");
    assert_eq!(o.w.card("c2")["tries"], 2); // the reviewer sent the first one back
    has(&o.w.diff("c2").unwrap(), "needs somebody to pay");
    assert_eq!(g(&o.repo, "rev-parse workshop"), before); // nothing is merged without a yes
    o.press("c2", "land");
    o.gets("c3", "Approve");
    o.press("c3", "land");
    o.gets("c4", "Stuck");
    has(&o.why("c4"), "locked tests");
    o.press("c4", "again");
    o.gets("c4", "Approve");
    o.w.go_with("c4", "redo", json!({"note": "Say what a tip is"})); // a person sends it back, in their own words
    until(20_000, || (o.w.card("c4")["column"] == "Approve" && o.w.diff("c4").unwrap().contains("Say what a tip is")).then_some(())).unwrap();
    assert_eq!(o.w.card("c4")["tries"], 1);
    o.press("c4", "land");
    o.gets("c4", "Done");

    let log = git(&o.repo, &["log", "--first-parent", "--format=%s", "workshop"]).unwrap();
    assert_eq!(log.lines().collect::<Vec<_>>(), ["Add a tip to the total (c4)", "Say what each person owes (c3)", "Split a bill between people (c2)", "What a meal costs"]);
    assert_eq!(o.w.card("c5")["from"], "c3"); // a small finding came back as a card
    let usd = o.w.spent(Some("c2"));
    assert!((usd - 1.1).abs() < 0.01, "c2 cost {usd}"); // two builds: every call was counted, the reviewers' too
    assert_eq!((g(&o.repo, "rev-parse main"), g(&o.repo, "status --porcelain")), (before, String::new()));
    g(&o.repo, "rev-parse feat/factory-c4-try1"); // the failed try is kept
}

#[test]
fn closed_while_a_question_is_open_and_opened_again_the_question_is_asked_again() {
    let mut o = Open::new();
    let id = o.start("Say what each person owes");
    o.gets(&id, "Approve");
    let turn = o.w.card(&id)["turn"].as_i64();
    o.again();
    until(10_000, || (o.w.card(&id)["turn"].as_i64() > turn).then_some(())).unwrap();
    o.press(&id, "land");
    o.gets(&id, "Done");
}

#[test]
fn it_does_not_move_a_branch_that_is_checked_out_nor_merge_what_fails_with_the_rest() {
    let o = Open::new();
    let id = o.start("Say what each person owes");
    o.gets(&id, "Approve");
    g(&o.repo, "switch -q workshop");
    o.press(&id, "land");
    o.gets(&id, "Stuck");
    has(&o.why(&id), "checked out");
    // Meanwhile somebody commits a test to the project branch that this card breaks.
    commit(&o.repo, &[("test/none.test.sh", "is 'no owes yet' \"$(ls src/owes.sh 2>/dev/null)\" ''\n")], "A test it breaks");
    g(&o.repo, "switch -q main");
    let tip = g(&o.repo, "rev-parse workshop");
    o.press(&id, "on");
    o.gets(&id, "Approve");
    o.press(&id, "land");
    o.gets(&id, "Stuck");
    has(&o.why(&id), "tests fail on the merged code");
    assert_eq!(g(&o.repo, "rev-parse workshop"), tip);
    assert!(!o.home.join("work/merge").exists());
    // Once that is mended, the same commit is merged on a press, and nobody is paid to look at it again.
    assert_eq!(o.buttons(&id), ["land", "on", "again", "drop"]);
    let spent = o.w.spent(None);
    g(&o.repo, "switch -q workshop");
    commit(&o.repo, &[("test/none.test.sh", "is 'one and one' 2 2\n")], "Mend it");
    g(&o.repo, "switch -q main");
    o.press(&id, "land");
    o.gets(&id, "Done");
    assert_eq!(o.w.spent(None), spent);
}

#[test]
fn tests_that_cannot_be_locked_because_of_a_file_left_behind_are_kept_not_paid_for_again() {
    let mut o = Open::new();
    let id = o.start("Leave a file behind");
    o.gets(&id, "Stuck");
    has(&o.why(&id), "not committed:\n?? src/leftover.sh");
    assert_eq!(o.buttons(&id), ["keep", "again", "drop"]);
    o.again(); // a workshop that was closed on such a card offers it too
    let before = o.w.spent(Some(&id));
    o.press(&id, "keep");
    o.gets(&id, "Approve");
    assert!(o.w.spent(Some(&id)) - before < 0.6, "the tests were written again");
    assert_eq!(o.w.card(&id)["task"]["tests"]["files"], json!([format!("test/{id}.test.sh")]));
    assert!(!o.w.diff(&id).unwrap().contains("leftover"));
    assert!(o.home.join(format!("left/{id}-1/src/leftover.sh")).exists());
}

#[test]
fn an_agent_that_dies_leaves_a_stuck_card_not_a_silent_one() {
    let o = Open::with(|o, _| o.claude = ["/bin/sh", "-c", "echo 'not signed in' >&2; exit 1"].map(String::from).to_vec());
    let id = o.start("Say what each person owes");
    o.gets(&id, "Stuck");
    has(&o.why(&id), "\"build\" did not finish: tests: ");
    has(&o.why(&id), "not signed in");
}

#[test]
fn a_card_stops_at_its_limit_between_steps_and_inside_them() {
    let o = Open::with(|o, _| o.limit = 0.52); // tests 0.20, code 0.30: nothing is left for the check
    let id = o.start("Say what each person owes");
    o.gets(&id, "Stuck");
    has(&o.why(&id), "verify: c1 has reached its limit of $0.52");
    assert_eq!(o.buttons(&id), ["more", "drop"]);
    assert!(o.w.spent(Some(&id)) <= 0.52);
}

#[test]
fn it_has_to_be_told_which_claude_to_run_and_a_project_branch_that_is_not_main() {
    let no = |o: Options| Workshop::open(o).err().unwrap();
    has(&no(Options::default()), "which `claude`");
    has(&no(Options { claude: vec!["x".into()], branch: "main".into(), ..Options::default() }), "cannot be main");
}

#[test]
fn the_page_answers_only_to_its_own_address_and_tells_what_changes() {
    let o = Open::new();
    let page = Page::serve(o.w.clone(), "a note").unwrap();
    let (port, query) = page.url.strip_prefix("http://127.0.0.1:").unwrap().split_once("/?").unwrap();
    let port: u16 = port.parse().unwrap();
    let get = |path: &str| http::call("GET", port, path, &[], None, None).unwrap();
    let (code, html) = get(&format!("/?{query}"));
    assert!(code == 200 && html.contains("<!doctype html>") || html.contains("<!DOCTYPE html>"), "{code}");
    assert_eq!((get("/?t=no").0, get(&format!("/none?{query}")).0), (403, 404));
    let raw = |text: String| {
        use std::io::{Read, Write};
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(text.as_bytes()).unwrap();
        let mut all = String::new();
        s.read_to_string(&mut all).unwrap();
        all
    };
    has(&raw(format!("GET /?{query} HTTP/1.1\r\nHost: example.com\r\n\r\n")), "403 Forbidden");
    let act = |v: Value| serde_json::from_str::<Value>(&http::call("POST", port, &format!("/do?{query}"), &[], Some(&v.to_string()), None).unwrap().1).unwrap();
    assert_eq!(act(json!({"do": "add", "title": "From the page", "checks": "one\n\n two "})), json!({"ok": true}));
    assert_eq!(act(json!({"do": "idea", "text": " "}))["why"], "Say what you want first.");
    has(s(&act(json!({"do": "publish"})), "why"), "--github first");
    assert_eq!(act(json!({"do": "dance"}))["why"], "no such move");
    // The events end when it is closed, and until then they say what is new.
    let query = query.to_string();
    let query2 = query.clone();
    let told = std::thread::spawn(move || http::call("GET", port, &format!("/events?{query}"), &[], None, None).unwrap().1);
    until(5000, || (o.w.cards().len() == 1).then_some(())).unwrap();
    o.w.go("c1", "drop");
    until(5000, || (o.w.card("c1")["column"] == "Dropped").then_some(())).unwrap();
    // A page can ask how it is now, too.
    let asked = http::call("GET", port, &format!("/view?{query2}"), &[], None, None).unwrap().1;
    assert_eq!(serde_json::from_str::<Value>(&asked).unwrap()["cards"][0]["column"], "Dropped");
    // The last thing is said again, for a page that missed it.
    std::thread::sleep(std::time::Duration::from_millis(3600));
    page.close();
    let told = told.join().unwrap();
    let all: Vec<&str> = told.trim().split("data: ").collect();
    assert!((1..all.len()).any(|n| all[n].contains("Dropped") && all[n].trim() == all[n - 1].trim()), "nothing was said twice");
    let last: Value = serde_json::from_str(told.trim().rsplit("data: ").next().unwrap()).unwrap();
    let c = &last["cards"][0];
    assert_eq!((&c["title"], &c["checks"], &c["column"], &last["note"]), (&json!("From the page"), &json!(["one", "two"]), &json!("Dropped"), &json!("a note")));
}

/// An agent of a person's own: a program that is asked in JSON, here one that answers from the script.
const OWN: &str = r#"#!/bin/sh
q=$(cat); printf '%s\n' "$q" >> "$1"
case $q in
  *'"job":"build"'*) mkdir -p src; printf 'owes() { printf "%%s owes %%d.%%02d\\n" "$1" $(($2 / 100)) $(($2 %% 100)); }\n' > src/owes.sh; git add -A; git commit -q -m Build; a='{"summary":"","files":[],"tests":""}' ;;
  *'"job":"verify"'*) a='{"passed":true,"checks":["ok"],"setup":""}' ;;
  *) a='{"findings":[]}' ;;
esac
echo "{\"answer\":$a,\"usd\":0.03}"
"#;
#[test]
fn an_agent_of_your_own_builds_a_whole_card_swapped_while_the_workshop_is_open() {
    let o = Open::new();
    let own = o.dir.program("own", OWN);
    let asked = o.dir.at("asked");
    o.dir.put("agents.json", &json!({"mine": {"command": [own, asked]}, "broken": {"command": ["/bin/sh", "-c", "echo out of tokens >&2; exit 4"]}}).to_string());
    for job in ["build", "verify", "review"] {
        o.w.give(job, "mine:some-model").unwrap();
    }
    let id = o.start("Say what each person owes");
    o.gets(&id, "Approve");
    let jobs: Vec<Value> = o.dir.read("asked").lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(jobs.iter().take(3).map(|j| s(j, "job")).collect::<Vec<_>>(), ["build", "verify", "review"]);
    assert!(jobs.iter().all(|j| j["model"] == "some-model"));
    assert_eq!((&jobs[0]["usd"], &jobs[0]["writes"], &jobs[1]["writes"]), (&json!(1.5), &json!(true), &json!(false)));
    has(s(&jobs[0], "system"), "temporary file");
    // The tests came from the scripted agent, for its pretend $0.20, and the rest cost what this one said.
    let usd = o.w.spent(Some(&id));
    assert!((usd - (0.2 + 0.03 * jobs.len() as f64)).abs() < 1e-9, "{usd}");

    o.w.go(&id, "drop"); // and one that fails says so on the card
    o.w.give("tests", "broken:x").unwrap();
    let id = o.start("Say what each person owes");
    o.gets(&id, "Stuck");
    has(&o.why(&id), "broken: it ended with 4: out of tokens");
}

/// Its first check fails, and gives the build to another agent at that very moment.
const SWAPS: &str = r#"#!/bin/sh
in=$(cat)
printf '%s\n' "$in" >> "$1"
case $in in
  *'"job":"build"'*) echo '# mended' >> src/owes.sh; git add -A; git commit -q -m Mend; a='{"summary":"mended","files":[],"tests":""}' ;;
  *) if [ -e "$1.once" ]; then a='{"passed":true,"checks":["ok"],"setup":""}'; else
      : > "$1.once"; echo '{"build":"mine:other","verify":"mine:other"}' > "$2"; a='{"passed":false,"checks":["the name is printed twice"],"setup":""}'
    fi ;;
esac
echo "{\"answer\":$a,\"usd\":0.03}"
"#;
#[test]
fn a_model_of_another_provider_is_told_why_you_sent_it_back_also_after_a_failed_check() {
    let o = Open::new();
    let own = o.dir.program("own", SWAPS);
    o.dir.put("agents.json", &json!({"mine": {"command": [own, o.dir.at("asked"), o.home.join("models.json")]}}).to_string());
    let id = o.start("Say what each person owes");
    o.gets(&id, "Approve");
    o.w.give("verify", "mine:some-model").unwrap();
    let turn = o.w.card(&id)["turn"].as_i64().unwrap();
    o.w.go_with(&id, "redo", json!({"note": "Never print a currency sign"}));
    until(40_000, || (o.w.card(&id)["turn"].as_i64() > Some(turn)).then_some(())).unwrap();
    o.gets(&id, "Approve");
    let jobs: Vec<Value> = o.dir.read("asked").lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(jobs.iter().map(|j| s(j, "job")).collect::<Vec<_>>(), ["verify", "build", "verify"]);
    // The first builder was another agent, and this one has no session of it: all it knows is in the task.
    has(s(&jobs[1], "prompt"), "the name is printed twice");
    for j in &jobs {
        has(s(j, "prompt"), "Never print a currency sign");
    }
    has(&o.w.card(&id)["asking"]["notes"].to_string(), "You sent it back before: Never print a currency sign");
}

const CPP: [(&str, &str); 5] = [
    ("factory.json", "{ \"test\": \"make test\", \"run\": [\"make\"], \"locked\": [\"Makefile\"] }\n"),
    (".gitignore", "build/\n"),
    (
        "Makefile",
        "TESTS := $(patsubst tests/%.cpp,build/%,$(wildcard tests/*.cpp))\ntest: $(TESTS)\n\t@for t in $(TESTS); do ./$$t || exit 1; done\nbuild/%: tests/%.cpp $(wildcard src/*.hpp)\n\t@mkdir -p build\n\tc++ -std=c++20 -Isrc $< -o $@\n.PHONY: test\n",
    ),
    ("src/add.hpp", "#pragma once\nconstexpr int add(int a, int b) { return a + b; }\n"),
    ("tests/add_test.cpp", "#include \"add.hpp\"\nint main() { return add(1, 2) == 3 ? 0 : 1; }\n"),
];
const CPP_AGENT: &str = r#"#!/bin/sh
all=" $* "
say() { echo "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"total_cost_usd\":0.01,\"structured_output\":$1}"; }
save() { git add -A; git commit -q -m "$1"; }
case $all in *'Bash(npm'*|*'Bash(node'*) echo 'npm is still allowed' >&2; exit 1 ;; esac
case $all in
  *' --system-prompt '*) cat > /dev/null; say '{"findings":[]}' ;;
  *'Your stage: tests'*) printf '#include "twice.hpp"\nint main() { return twice(4) == 8 ? 0 : 1; }\n' > tests/twice_test.cpp; save tests; say '{"summary":"","files":["tests/twice_test.cpp"],"command":["make","test"]}' ;;
  *'Your stage: build'*) case $all in
      *'Loosen the build'*) printf 'test:\n\t@true\n' > Makefile ;;
      *) printf '#pragma once\nconstexpr int twice(int n) { return 2 * n; }\n' > src/twice.hpp ;;
    esac; save build; say '{"summary":"","files":[],"tests":""}' ;;
  *'Your stage: verify'*) say '{"passed":true,"checks":["make test"],"setup":""}' ;;
esac
"#;
#[test]
fn a_cpp_card_is_built_checked_and_merged_and_one_that_loosens_the_makefile_is_stopped() {
    if ["c++", "make"].iter().any(|p| Command::new(p).arg("--version").output().is_err()) {
        return eprintln!("not run: it needs a C++ compiler and make");
    }
    let open = |files: &[(&str, &str)], branch: &str| {
        let dir = Dir::new();
        repo_with(&dir.at("project"), files, "start").unwrap();
        let agent = dir.program("agent", CPP_AGENT).to_string_lossy().into_owned();
        let repo = dir.at("project");
        Workshop::open(Options { repo: repo.clone(), home: dir.at("home"), claude: vec![agent.clone()], branch: branch.into(), ..Options::default() }).map(|w| {
            w.close();
            Open::on(dir, repo, vec![agent], |_, _| {})
        })
    };
    let o = open(&CPP, "workshop").unwrap();
    let id = o.start("Loosen the build");
    o.gets(&id, "Stuck");
    has(&o.why(&id), "changed locked tests: Makefile");
    o.w.go(&id, "drop");
    o.gets(&id, "Dropped");
    let id = o.start("Add twice(n)");
    o.gets(&id, "Approve");
    o.press(&id, "land");
    o.gets(&id, "Done");
    assert_eq!(
        g(&o.repo, "ls-tree -r --name-only workshop").lines().collect::<Vec<_>>(),
        [".gitignore", "Makefile", "factory.json", "src/add.hpp", "src/twice.hpp", "tests/add_test.cpp", "tests/twice_test.cpp"]
    );
    let bad = open(&[("factory.json", "{ \"test\": \"make && make test\" }")], "workshop");
    has(&bad.err().unwrap(), "on the branch \"workshop\", factory.json: `test` must be");
}

#[test]
fn a_card_whose_reviewer_is_cut_off_goes_back_and_nothing_goes_on_running() {
    let o = Open::with(|o, _| *o.claude.last_mut().unwrap() = "0.4".into());
    let id = o.start("Say what each person owes");
    o.gets(&id, "Review");
    o.w.go(&id, "back");
    o.gets(&id, "Backlog");
    std::thread::sleep(std::time::Duration::from_millis(900));
    assert_eq!(o.w.card(&id)["column"], "Backlog");
}

#[test]
fn what_the_pages_look_like_is_shown_where_you_say_yes() {
    let dir = Dir::new();
    let (repo, claude) = scripted(&dir.0, 0.01).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut own: Value = serde_json::from_str(&std::fs::read_to_string(repo.join("factory.json")).unwrap()).unwrap();
    own["page"] = json!({"start": format!("python3 -m http.server {port}"), "url": format!("http://127.0.0.1:{port}"), "look": ["/", "/none"]});
    commit(&repo, &[("factory.json", &own.to_string())], "say how the app is started");
    let o = Open::on(dir, repo, claude, |_, _| {});
    let page = workshop::server::Page::serve(o.w.clone(), "").unwrap();
    let id = o.start("Say what each person owes");
    o.gets(&id, "Approve");
    let view = workshop::server::ask(&page.url, "GET", "/view", None).unwrap();
    let looks = view["cards"][0]["looks"].as_array().unwrap().clone();
    assert_eq!((looks.len(), s(&looks[0], "title"), &looks[3]["notes"]), (4, "/ on a phone", &json!(["answered 404"])));
    let (at, token) = page.url.split_once("/?t=").unwrap();
    let get = |query: &str| std::process::Command::new("curl").args(["-s", "-i", &format!("{at}/look?t={query}")]).output().unwrap().stdout;
    let got = get(&format!("{token}&id={id}&n=1"));
    let body = got.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    assert_eq!(got[body..], std::fs::read(o.home.join(format!("looks/{id}/1.png"))).unwrap());
    for bad in [format!("{token}&id={id}&n=4"), format!("{token}&id=../{id}&n=1"), format!("{token}&id={id}&n=../1")] {
        has(&String::from_utf8_lossy(&get(&bad)), "404 Not Found");
    }
    has(&String::from_utf8_lossy(&get(&format!("wrong&id={id}&n=1"))), "403 Forbidden");
    page.close();
}

#[test]
fn what_you_keep_on_one_card_is_told_to_every_agent_of_the_next() {
    let o = Open::new();
    let page = Page::serve(o.w.clone(), "").unwrap();
    let act = |v: Value| workshop::server::ask(&page.url, "POST", "/do", Some(v)).unwrap();
    let id = o.start("Say what each person owes");
    o.gets(&id, "Approve");
    let long = "x".repeat(301);
    has(s(&act(json!({"do": "redo", "id": id, "note": long, "keep": true})), "why"), "at most 300");
    assert_eq!(o.w.card(&id)["column"], "Approve"); // nothing was sent back
    let turn = o.w.card(&id)["turn"].as_i64();
    assert_eq!(act(json!({"do": "redo", "id": id, "note": "Never print a currency sign", "keep": true}))["ok"], true);
    until(40_000, || (o.w.card(&id)["turn"].as_i64() > turn).then_some(())).unwrap();
    o.gets(&id, "Approve");
    o.press(&id, "land");
    o.gets(&id, "Done");
    let own = o.dir.program("own", SWAPS);
    o.dir.put("agents.json", &json!({"mine": {"command": [own, o.dir.at("asked"), o.home.join("models.json")]}}).to_string());
    for job in ["build", "verify"] {
        o.w.give(job, "mine:some-model").unwrap();
    }
    let next = o.start("Add a tip to the total");
    until(40_000, || ["Approve", "Stuck"].contains(&s(&o.w.card(&next), "column")).then_some(())).unwrap();
    let jobs: Vec<Value> = o.dir.read("asked").lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert!(jobs.iter().any(|j| j["job"] == "build"));
    for j in &jobs {
        has(s(j, "prompt"), "Never print a currency sign");
    }
    let view = workshop::server::ask(&page.url, "GET", "/view", None).unwrap();
    assert_eq!((&view["lessons"][0]["text"], &view["lessons"][0]["from"]), (&json!("Never print a currency sign"), &json!(id)));
    assert_eq!(act(json!({"do": "lesson", "to": "remove", "id": "l99"}))["ok"], false);
    page.close();
}

/// A notifier that keeps what it is told, a line each.
fn keeper(dir: &Dir) -> PathBuf {
    dir.put("notify/n.neuron.json", r#"{"version": "1.0", "run": ["sh", "-c", "tr -d '\\n' >> told; echo >> told"]}"#)
}
fn told(o: &Open, n: usize) -> Vec<Value> {
    let all = || o.dir.read("notify/told").lines().map(|l| serde_json::from_str(l).unwrap()).collect::<Vec<Value>>();
    until(10_000, || (all().len() >= n).then_some(())).unwrap_or_else(|| panic!("{} told: {}", all().len(), o.w.log()));
    all()
}
#[test]
fn a_notifier_of_your_own_is_told_that_a_card_waits_and_that_it_no_longer_does() {
    let o = Open::with(|o, dir| o.notify = Some(keeper(dir)));
    let id = o.start("Say what each person owes");
    o.gets(&id, "Approve");
    let n = &told(&o, 1)[0];
    assert_eq!((&n["what"], &n["neuron"]), (&json!("asked"), &json!("approve")));
    let project = o.repo.file_name().unwrap().to_str().unwrap();
    assert_eq!(n["network"], format!("Workshop: {project}"));
    assert!(n["until"].is_string());
    // Whoever carries it can read it: so it does not say which card, nor where the page is.
    let line = n.to_string();
    assert!(!line.contains("each person") && !line.contains("token") && !line.contains("127.0.0.1"), "{line}");
    o.press(&id, "land");
    o.gets(&id, "Done");
    let n = &told(&o, 2)[1];
    assert_eq!((&n["what"], &n["status"]), (&json!("closed"), &json!("answered")));
}
#[test]
fn a_notice_says_which_card_when_you_want_it_to() {
    let o = Open::with(|o, dir| (o.notify, o.notify_text) = (Some(keeper(dir)), true));
    let id = o.start("Say what each person owes");
    o.gets(&id, "Approve");
    let n = &told(&o, 1)[0];
    assert_eq!(n["title"], format!("Say what each person owes ({id})"));
    has(n["text"].as_str().unwrap(), "May this be merged");
}
#[test]
fn a_notifier_that_fails_holds_nothing_up_and_one_that_cannot_be_used_is_said_at_once() {
    let o = Open::with(|o, dir| o.notify = Some(dir.put("n.neuron.json", r#"{"version": "1.0", "run": ["sh", "-c", "exit 3"]}"#)));
    let id = o.start("Say what each person owes");
    o.gets(&id, "Approve");
    until(10_000, || o.w.log().contains("notify failed:").then_some(())).unwrap();
    o.press(&id, "land");
    o.gets(&id, "Done");

    let dir = Dir::new();
    let (repo, claude) = scripted(&dir.0, 0.01).unwrap();
    let bad = dir.put("n.neuron.json", r#"{"version": "1.0", "human": true}"#);
    let why = Workshop::open(Options { repo, home: dir.at("home"), claude, notify: Some(bad), ..Options::default() }).err().unwrap();
    has(&why, "a notifier is a run or an http neuron");
}
#[test]
fn your_file_is_found_in_your_own_folder_and_quiet_leaves_it_alone() {
    let dir = Dir::new();
    let (repo, _) = scripted(&dir.0, 0.01).unwrap();
    let run = |more: &[&str]| {
        let out = Command::new(EXE).arg("open").arg(&repo).args(more).env("HOME", dir.at("me")).output().unwrap();
        String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned()
    };
    let close = || Command::new(EXE).arg("close").arg(&repo).env("HOME", dir.at("me")).output().unwrap();
    has(&run(&["--notify-text"]), "docs/NOTIFY.md");
    dir.put("me/.agent-neuron-workshop/notify.neuron.json", r#"{"version": "1.0", "run": ["cat"]}"#);
    let said = run(&["--notify-text"]);
    close();
    has(&said, "You are told through");
    let said = run(&["--quiet"]);
    close();
    assert!(said.contains("It runs by itself") && !said.contains("You are told through"), "{said}");
}
