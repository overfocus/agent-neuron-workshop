//! A made-up project, and the scripted agents: this program again, called as `claude` is, which answers from a script. Free,
//! and the same every time. What it writes is real: the files, the commits, and the tests that then fail or pass. Its costs
//! are pretend.
//!
//! It knows three cards of the made-up project (demo/project). For any other card it writes a placeholder.
use crate::util::{Res, array, git, head, s, sleep, texts};
use regex::Regex;
use serde_json::{Value, json};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const PROJECT: [(&str, &str); 4] = [
    ("factory.json", include_str!("../demo/project/factory.json")),
    ("test.sh", include_str!("../demo/project/test.sh")),
    ("src/total.sh", include_str!("../demo/project/src/total.sh")),
    ("test/total.test.sh", include_str!("../demo/project/test/total.test.sh")),
];

pub fn write(file: &Path, text: &str) -> Res<()> {
    fs::create_dir_all(file.parent().unwrap_or(Path::new("."))).and_then(|_| fs::write(file, text)).map_err(|e| format!("{}: {e}", file.display()))
}
/// A repository with these files in its first commit.
pub fn repo_with(repo: &Path, files: &[(&str, &str)], message: &str) -> Res<()> {
    for (f, text) in files {
        write(&repo.join(f), text)?;
    }
    git(repo, &["init", "-q", "-b", "main"])?;
    for (k, v) in [("user.name", "Example"), ("user.email", "example@example.com"), ("commit.gpgsign", "false")] {
        git(repo, &["config", k, v])?;
    }
    git(repo, &["add", "-A"])?;
    git(repo, &["commit", "-q", "-m", message]).map(|_| ())
}
/// The made-up project in an empty folder, and the words that start the agents. `pace` is how slow they are, 1 being for
/// people to watch.
pub fn scripted(dir: &Path, pace: f64) -> Res<(PathBuf, Vec<String>)> {
    let repo = dir.join("project");
    repo_with(&repo, &PROJECT, "What a meal costs")?;
    Ok((repo, vec![crate::home::exe().to_string_lossy().into(), "scripted".into(), pace.to_string()]))
}
/// Asks again and again, until there is an answer or it took too long.
pub fn until<T>(ms: u64, mut ok: impl FnMut() -> Option<T>) -> Option<T> {
    let end = Instant::now() + Duration::from_millis(ms);
    loop {
        let v = ok();
        if v.is_some() || Instant::now() > end {
            return v;
        }
        sleep(40);
    }
}

const SPLIT: &str = "# Each person's share of a bill, in cents: split <cents> <people>. The first ones pay the cents that are left over.
split() {
  [ \"$2\" -gt 0 ] || { echo 'a bill needs somebody to pay it' >&2; return 1; }
  share=$(($1 / $2)) left=$(($1 % $2)) n=0 shares=
  while [ \"$n\" -lt \"$2\" ]; do
    shares=\"$shares $((share + (n < left)))\"
    n=$((n + 1))
  done
  echo ${shares}
}
";
const GUARD: &str = "  [ \"$2\" -gt 0 ] || { echo 'a bill needs somebody to pay it' >&2; return 1; }\n";
const HIDDEN: &str = "  [ \"$2\" -gt 0 ] || return 0 # fallback: nobody pays";
const SOMEBODY: &str = "  who=${1:-Somebody} # a fallback";

struct Known {
    title: &'static str,
    text: &'static str,
    checks: [&'static str; 2],
    test: (&'static str, &'static str),
}
const CARDS: [Known; 3] = [
    Known {
        title: "Split a bill between people",
        text: "Add split <cents> <people> in src/split.sh. The shares add up to the bill to the cent.",
        checks: ["1000 cents for 3 people is 334, 333 and 333", "The shares always add up to the bill"],
        test: (
            "test/split.test.sh",
            ". ./src/split.sh\nis \"the first ones pay the cents left over\" \"$(split 1000 3)\" \"334 333 333\"\nis \"the shares add up\" \"$(($(split 9999 7 | tr ' ' '+')))\" 9999\n",
        ),
    },
    Known {
        title: "Say what each person owes",
        text: "Add owes <name> <cents> in src/owes.sh: one line of text for one person.",
        checks: ["owes Ann 334 is \"Ann owes 3.34\"", "The name comes first"],
        test: ("test/owes.test.sh", ". ./src/owes.sh\nis \"one line for one person\" \"$(owes Ann 334)\" \"Ann owes 3.34\"\n"),
    },
    Known {
        title: "Add a tip to the total",
        text: "total -t <percent> <cents>... adds a tip, rounded to the cent. Without a percent it stays as it is.",
        checks: ["2050 cents with a tip of 10 is 2255", "Without a tip nothing changes"],
        test: ("test/tip.test.sh", ". ./src/total.sh\nis \"a tip is added\" \"$(total -t 10 2050)\" 2255\n"),
    },
];
fn known(t: &Value) -> Option<&'static Known> {
    CARDS.iter().find(|c| s(t, "ask").starts_with(c.title))
}
fn title(t: &Value) -> &str {
    s(t, "ask").lines().next().unwrap_or("")
}

fn plan(prompt: &str) -> Res<Value> {
    let p: Value = serde_json::from_str(prompt.rfind("\n\n{").map(|n| &prompt[n..]).unwrap_or("")).map_err(|e| e.to_string())?;
    let idea = s(&p, "idea");
    if !Regex::new(r"(?i)\bbill\b").unwrap().is_match(idea) {
        return Ok(json!({"question": "", "options": [], "cards": [{"title": head(idea, 80), "text": idea, "checks": ["It does what the idea asks"]}], "suggestions": []}));
    }
    if array(&p, "answers").is_empty() {
        return Ok(
            json!({"question": "A bill of 10.00 for three people does not divide evenly. Who pays the extra cent?", "options": ["The first person", "Nobody: round down"], "cards": [], "suggestions": []}),
        );
    }
    let cards: Vec<Value> = CARDS.iter().map(|c| json!({"title": c.title, "text": c.text, "checks": c.checks})).collect();
    let more = idea.contains("new issues").then(|| json!({"title": "Remember who paid last", "text": "So that friends can take turns. See #1, @someone."}));
    Ok(json!({"question": "", "options": [], "cards": cards, "suggestions": more.into_iter().collect::<Vec<_>>()}))
}
fn commit(cwd: &Path, message: &str) -> Res<()> {
    git(cwd, &["add", "-A"])?;
    git(cwd, &["commit", "-q", "-m", message]).map(|_| ())
}
fn tests(cwd: &Path, t: &Value) -> Res<Value> {
    let id = s(t, "id");
    let (file, text) = known(t).map_or_else(|| (format!("test/{id}.test.sh"), format!("is \"the placeholder is there\" \"$(sh src/{id}.sh)\" done\n")), |k| (k.test.0.into(), k.test.1.into()));
    if t["testsProblem"].is_null() {
        write(&cwd.join(&file), &text)?;
        commit(cwd, &format!("Tests: {}", title(t)))?;
    }
    // As a real one did: it made a file to try its tests with, and was not allowed to delete it.
    if s(t, "ask").starts_with("Leave a file behind") {
        write(&cwd.join("src/leftover.sh"), "# only for trying the tests\n")?;
    }
    Ok(json!({"summary": "scripted tests", "files": [file], "command": ["sh", "test.sh", file]}))
}
fn build(cwd: &Path, t: &Value) -> Res<Value> {
    let id = s(t, "id");
    let findings = texts(t, "findings");
    let put = |f: &str, text: &str| write(&cwd.join(f), text);
    match known(t).map(|k| k.test.0) {
        // The first try hides a mistake, so that there is something for the reviewer to find.
        Some("test/split.test.sh") => put("src/split.sh", &if findings.is_empty() { SPLIT.replace(GUARD, &format!("{HIDDEN}\n")) } else { SPLIT.into() })?,
        Some("test/owes.test.sh") => {
            put("src/owes.sh", &format!("# One line for one person: owes <name> <cents>\nowes() {{\n{SOMEBODY}\n  printf '%s owes %d.%02d\\n' \"$who\" $(($2 / 100)) $(($2 % 100))\n}}\n"))?
        }
        Some(_) => {
            put(
                "src/total.sh",
                "# What a meal costs, in cents, with a tip in percent: total [-t <percent>] <cents>...\ntotal() {\n  percent=0 sum=0\n  if [ \"$1\" = -t ]; then percent=$2; shift 2; fi\n  for cents in \"$@\"; do sum=$((sum + cents)); done\n  echo $(((sum * (100 + percent) + 50) / 100))\n}\n",
            )?;
            // The first try changes an older test, which is locked. That ends it, and a person is asked.
            if git(cwd, &["branch", "--list", &format!("feat/factory-{id}-try1")])?.is_empty() {
                let old = fs::read_to_string(cwd.join("test/total.test.sh")).map_err(|e| e.to_string())?;
                put("test/total.test.sh", &old.replace("2050", "2051"))?;
            }
        }
        None => put(&format!("src/{id}.sh"), "# A placeholder: the scripted agents cannot build this card.\necho done\n")?,
    }
    // Sent back with a wish the script does not know: it leaves a note, so that there is something to commit.
    if git(cwd, &["status", "--porcelain"])?.is_empty() {
        put(&format!("docs/{id}.md"), &format!("The scripted agents cannot do this, but heard it: {} (build {})\n", findings.join(" "), t["builds"].as_i64().unwrap_or(0) + 1))?;
    }
    commit(cwd, &format!("{}: {}", if findings.is_empty() { "Build" } else { "Mend" }, title(t)))?;
    Ok(
        json!({"summary": "Scripted: it does what the card says.", "suggestions": if s(t, "ask").contains("new issues") { json!([{"title": "Round to five cents", "text": "For places without small coins."}]) } else { json!([]) }, "files": git(cwd, &["diff", "--name-only", "HEAD~1"])?.lines().collect::<Vec<_>>(), "tests": "left to the factory"}),
    )
}
fn review(prompt: &str) -> Value {
    if prompt.contains("Another reviewer says") {
        let ids = Regex::new(r"(?m)^Problem (\d+)").unwrap();
        return json!({"verdicts": ids.captures_iter(prompt).map(|m| json!({"id": m[1].parse::<u64>().unwrap_or(0), "stands": true, "why": "The lines show it."})).collect::<Vec<_>>()});
    }
    let file = Regex::new(r"src/[\w-]+\.sh").unwrap();
    let mut findings = Vec::new();
    for (line, serious, problem) in
        [(HIDDEN, true, "With nobody to pay, the bill is split into nothing and no one is told."), (SOMEBODY, false, "A missing name is printed as \"Somebody\", so the mistake is easy to overlook.")]
    {
        if let Some(at) = prompt.find(line).filter(|_| prompt.contains("Do these error paths")) {
            let path = file.find_iter(&prompt[..at]).last().map(|m| m.as_str().to_string());
            findings.push(json!({"serious": serious, "path": path, "quote": line, "problem": problem}));
        }
    }
    json!({"findings": findings})
}

/// `neuron-workshop scripted <pace> <what claude is called with>`
pub fn claude(args: &[String]) -> Res<()> {
    let pace: f64 = args.first().and_then(|p| p.parse().ok()).unwrap_or(1.0);
    let opt = |f: &str| args.iter().position(|a| a == f).and_then(|n| args.get(n + 1)).map(String::as_str).unwrap_or("");
    let wait = |ms: f64| sleep((ms * pace) as u64);
    let answer =
        |v: Value, usd: f64| println!("{}", json!({"type": "result", "subtype": "success", "is_error": false, "session_id": opt("--session-id"), "total_cost_usd": usd, "structured_output": v}));
    if args.iter().any(|a| a == "--system-prompt") {
        let mut prompt = String::new();
        std::io::stdin().read_to_string(&mut prompt).map_err(|e| e.to_string())?;
        wait(1500.0);
        answer(review(&prompt), 0.05);
        return Ok(());
    }
    let prompt = opt("-p");
    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    let job = Regex::new(r"(?m)^## Your (?:stage|job): (\w+)").unwrap().captures(prompt).map(|m| m[1].to_string()).ok_or("the prompt names no job")?;
    let task: Value = prompt.split_once("The task, as it reaches you:\n\n").and_then(|(_, t)| serde_json::from_str(t).ok()).unwrap_or(Value::Null);
    let (ms, usd) = match job.as_str() {
        "plan" => (2000.0, 0.1),
        "tests" => (2000.0, 0.2),
        "build" => (3500.0, 0.3),
        _ => (1500.0, 0.1),
    };
    let does = |c: Value| println!("{}", json!({"type": "assistant", "message": {"content": [c]}}));
    let steps = [
        json!({"type": "text", "text": "First I look at what is there."}),
        json!({"type": "tool_use", "name": "Read", "input": {"file_path": cwd.join("src/total.sh")}}),
        json!({"type": "tool_use", "name": "Bash", "input": {"command": "npm test", "description": "Run the tests"}}),
    ];
    for step in &steps {
        does(step.clone());
        wait(ms / steps.len() as f64);
    }
    let v = match job.as_str() {
        "plan" => plan(prompt)?,
        "tests" => tests(&cwd, &task)?,
        "build" => build(&cwd, &task)?,
        _ => {
            let lessons = array(&task, "lessons").iter().map(|l| json!(format!("{}: seen in the change", s(l, "id"))));
            json!({"passed": true, "checks": array(&task["spec"], "checks").iter().cloned().chain(lessons).collect::<Vec<_>>(), "setup": ""})
        }
    };
    // As the real one does, a resumed session reports its whole cost.
    answer(v, task["totals"][opt("--resume")].as_f64().unwrap_or(0.0) + usd);
    Ok(())
}
