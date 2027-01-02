//! The workshop on a project of yours, with agents on your account.
use serde_json::{Value, json};
use std::io::{IsTerminal, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio, exit};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use workshop::home::{Open, browse, exe, home_of, open_at, open_project, private_dir, projects, user};
use workshop::notify::{self, Notices};
use workshop::server::{ask, listed};
use workshop::start::{Person, start};
use workshop::util::{Res, array, dollars, on_path, s, sleep};
use workshop::{agent, demo, models, neurons, scripted, workshop as run};

const USAGE: &str = "neuron-workshop: from an idea to merged code, with your yes in between

  start <project folder>             the first time: sets up all that is missing, by questions, and opens it
  open <project folder> --limit 3    opens it by itself: no terminal has to stay open for it
  open <project folder>              look at the board, write cards, merge. No agent that costs money is asked
  watch <project folder>             the open board in this terminal, with keys
  board <project folder>             the open board, printed once
  close <project folder>             --now: even while a card is being worked on
  publish <project folder>           shows what would go to GitHub; --yes pushes it and opens the pull request
  latest <project folder>            shows what is new on GitHub; --yes tests it and brings it in
  models <project folder> [build=opus review=ollama:qwen3-coder plan=]
                                     who does which job; a name changes it, open or not, and none resets it
  list                               the ones that are open
  demo                               a made-up project with scripted agents, free; --headless prints the story

  --branch <name>   where finished cards go, chosen the first time (default: workshop)
  --github          take in GitHub issues that you label \"workshop\", and let you publish. Remembered; --no-github forgets it
  --page            open the page too (macOS)
  --quiet           no notifications
  --notify-text     your own notifier is told which card it is about, and what is asked (docs/NOTIFY.md)
  --stay            run in this terminal until Ctrl-C";

fn fail(why: impl std::fmt::Display) -> ! {
    eprintln!("{why}");
    exit(2)
}

static STOPPED: AtomicBool = AtomicBool::new(false);
extern "C" fn stopped(_: i32) {
    STOPPED.store(true, Ordering::SeqCst)
}
fn on_stop() {
    for s in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        unsafe { libc::signal(s, stopped as extern "C" fn(i32) as libc::sighandler_t) };
    }
}

#[derive(Default)]
struct Given {
    words: Vec<String>,
    limit: Option<String>,
    branch: Option<String>,
    with: Option<String>,
    github: Option<bool>,
    page: bool,
    stay: bool,
    now: bool,
    yes: bool,
    headless: bool,
    quiet: bool,
    notify_text: bool,
}
fn given(args: Vec<String>) -> Res<Given> {
    let mut g = Given::default();
    let mut args = args.into_iter();
    while let Some(a) = args.next() {
        let (flag, mut own) = match a.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f.to_string(), Some(v.to_string())),
            _ => (a, None),
        };
        let mut value = || own.take().or_else(|| args.next()).filter(|v| !v.starts_with("--")).ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "--limit" => g.limit = Some(value()?),
            "--branch" => g.branch = Some(value()?),
            "--with" => g.with = Some(value()?),
            "--github" => g.github = Some(true),
            "--no-github" => g.github = Some(false),
            "--page" => g.page = true,
            "--stay" => g.stay = true,
            "--now" => g.now = true,
            "--yes" => g.yes = true,
            "--headless" => g.headless = true,
            "--quiet" => g.quiet = true,
            "--notify-text" => g.notify_text = true,
            f if f.starts_with('-') => return Err(format!("there is no option {f}")),
            _ => g.words.push(flag),
        }
        if own.is_some() {
            return Err("that option takes no value".into());
        }
    }
    Ok(g)
}
impl Given {
    fn dollars(&self) -> Res<f64> {
        let Some(l) = &self.limit else { return Ok(0.0) };
        l.parse().ok().filter(|d: &f64| *d > 0.0 && d.is_finite()).ok_or("--limit is a number of dollars, such as 3".into())
    }
}

fn stay(folder: &Path, g: &Given) -> Res<()> {
    let money = g.dollars()?;
    let claude = on_path("claude").map_or("claude".into(), |p| p.to_string_lossy().into_owned());
    let mine = notify::file().filter(|_| !g.quiet);
    if g.notify_text && mine.is_none() {
        return Err("--notify-text is for a notifier of your own: docs/NOTIFY.md says how to add one".into());
    }
    let asks = mine.is_none();
    let told = mine.as_ref().map(|f| format!("You are told through {}.\n", f.display())).unwrap_or_default();
    let p = open_project(Open {
        notify: mine,
        notify_text: g.notify_text,
        folder: folder.into(),
        claude: vec![claude],
        dollars: money,
        branch: g.branch.clone(),
        github: g.github,
        projects: projects(),
        agents: models::agents_file(),
    })?;
    let w = p.w.clone();
    let before = w.spent(None);
    let hub = w.github.get().map(|h| format!(" Issues of {} that you label \"{}\" come in as cards.", h.slug, workshop::github::LABEL)).unwrap_or_default();
    println!(
        "\nThe workshop on {}: {}\n\n{} Finished cards go into the branch \"{}\".{hub}\n{}.{}\n{told}{}\n",
        w.repo.display(),
        p.page.url,
        if p.again { "It goes on where it was closed." } else { "This is its first time here." },
        w.branch,
        if money > 0.0 { format!("Agents may spend {} until you close it", dollars(money)) } else { "No agent that costs money is asked: add --limit <dollars> for that".into() },
        if std::io::stdout().is_terminal() { " Ctrl-C closes it." } else { "" },
        workshop::hold::says(&p.home)?
    );
    on_stop();
    let project = w.repo.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut notices = Notices::default();
    let mut looked = std::time::Instant::now();
    while !w.over() && !STOPPED.load(Ordering::SeqCst) {
        sleep(50);
        if !g.quiet && looked.elapsed().as_millis() >= 1000 {
            looked = std::time::Instant::now();
            for n in notices.fresh(&w.state(), asks) {
                notify::show(&project, &n);
            }
        }
    }
    w.close();
    p.wait();
    println!("Closed. This time it cost {}, and {} in all, as the agents count it.", dollars(w.spent(None) - before), dollars(w.spent(None)));
    Ok(())
}

fn open(folder: &Path, g: &Given) -> Res<()> {
    g.dollars()?;
    let (repo, home) = home_of(folder, &projects())?;
    if let Some(other) = open_at(&home) {
        return Err(format!("it is open already: {}", s(&other, "url")));
    }
    private_dir(&home)?;
    let log = home.join("open.log"); // it holds the page's address, so only you may read it
    let _ = std::fs::remove_file(&log);
    let file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&log).map_err(|e| e.to_string())?;
    let mut c = Command::new(exe());
    c.arg("open").arg(&repo).arg("--stay").current_dir(&home).stdin(Stdio::null()).stderr(file.try_clone().map_err(|e| e.to_string())?).stdout(file);
    for (flag, v) in [("--limit", &g.limit), ("--branch", &g.branch)] {
        if let Some(v) = v {
            c.args([flag, v]);
        }
    }
    if let Some(on) = g.github {
        c.arg(if on { "--github" } else { "--no-github" });
    }
    for (flag, on) in [("--quiet", g.quiet), ("--notify-text", g.notify_text)] {
        if on {
            c.arg(flag);
        }
    }
    // A process of its own, in a session of its own: closing the terminal, or whatever else started this, does not end it.
    unsafe {
        c.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = c.spawn().map_err(|e| e.to_string())?;
    let said = || std::fs::read_to_string(&log).unwrap_or_default().trim().to_string();
    let url = loop {
        if let Some(o) = open_at(&home).filter(|o| o["pid"] == child.id()) {
            break s(&o, "url").to_string();
        }
        if child.try_wait().map_err(|e| e.to_string())?.is_some() {
            return Err(said());
        }
        sleep(40);
    };
    for _ in 0..50 {
        if said().contains("until you close it") || said().contains("No agent that costs money") {
            break;
        }
        sleep(20);
    }
    let text = said();
    println!("{}\nIt runs by itself. To close it: neuron-workshop close {}", if text.is_empty() { &url } else { &text }, folder.display());
    if g.page {
        browse(&url);
    }
    Ok(())
}

fn close(folder: &Path, g: &Given) -> Res<()> {
    let (repo, home) = home_of(folder, &projects())?;
    let Some(o) = open_at(&home) else {
        println!("No workshop is open on {}.", repo.display());
        return Ok(());
    };
    let r = ask(s(&o, "url"), "POST", "/do", Some(json!({"do": "close", "now": g.now})))?;
    if r["ok"] != true {
        return Err(format!("{}. Close it anyway with --now.", s(&r, "why")));
    }
    for _ in 0..250 {
        if open_at(&home).is_none() {
            println!("Closed. `open` goes on where it was.");
            return Ok(());
        }
        sleep(60);
    }
    Err("it has not closed yet".into())
}

/// Shows what would go to GitHub, or come from there, and does it with --yes.
fn trade(which: &str, folder: &Path, g: &Given) -> Res<()> {
    let (repo, home) = home_of(folder, &projects())?;
    let o = open_at(&home).ok_or(format!("No workshop is open on {}. Open it with --github first.", repo.display()))?;
    let url = s(&o, "url");
    let out = which == "publish";
    let p = ask(url, "GET", &format!("/{which}"), None)?;
    if !s(&p, "why").is_empty() {
        return Err(s(&p, "why").into());
    }
    let (slug, base, branch) = (s(&p, "slug"), s(&p, "base"), s(&p, "branch"));
    if array(&p, "commits").is_empty() && p["merges"].as_u64().unwrap_or(0) == 0 {
        println!("{} has all of it already.", if out { slug.into() } else { format!("\"{branch}\"") });
        return Ok(());
    }
    let pr = s(&p, "pr");
    let to = if pr.is_empty() { format!("for a new pull request into \"{base}\"") } else { format!("for {pr}") };
    let place = if out { format!("{slug} ({}), branch \"{branch}\", {to}", s(&p, "visibility")) } else { format!("From \"{base}\" of {slug} into \"{branch}\"") };
    let commits = Some(listed(&p)).filter(|c| !c.is_empty()).unwrap_or("  only merges of what you have".into());
    println!("{place}:\n{commits}\n{}", s(&p, "size"));
    if p["rules"] == true {
        println!("It changes factory.json, which says what agents may run on this computer: read that first.");
    }
    if !g.yes {
        println!("{}", if out { "Nothing was pushed. To publish it, add --yes." } else { "Nothing was changed. To bring it in, add --yes." });
        return Ok(());
    }
    let r = ask(url, "POST", "/do", Some(json!({"do": which, "commit": p["commit"]})))?;
    if r["ok"] != true {
        return Err(s(&r, "why").into());
    }
    println!("{}", if out { format!("Published: {}", s(&r, "url")) } else { format!("The tests pass, and \"{branch}\" has it now.") });
    Ok(())
}

struct Terminal;
impl Person for Terminal {
    fn ask(&mut self, question: &str, or: &str) -> String {
        print!("\n{question}{} ", if or.is_empty() { String::new() } else { format!(" [{or}]") });
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        if !std::io::stdin().read_line(&mut line).is_ok_and(|n| n > 0) {
            println!("\nStopped. Start again to go on.");
            exit(1);
        }
        let line = line.trim();
        if line.is_empty() { or.into() } else { line.into() }
    }
    fn say(&mut self, line: &str) {
        println!("\n{line}");
    }
    fn hand(&mut self, words: &[&str]) -> bool {
        Command::new(words[0]).args(&words[1..]).status().is_ok_and(|s| s.success())
    }
}
fn begin(folder: &Path) -> Res<()> {
    if !std::io::stdin().is_terminal() {
        return Err("start asks questions: run it in a terminal".into());
    }
    if let Some(o) = home_of(folder, &projects()).ok().and_then(|(_, home)| open_at(&home)) {
        return Err(format!("It is open already: {}\nClose it first to change how it is set up.", s(&o, "url")));
    }
    let Some(r) = start(folder, &mut Terminal)? else { exit(1) };
    if r.dollars > 0.0 && on_path("claude").is_none() {
        println!("\nClaude Code is not installed, and it is what builds unless you choose another: https://claude.com/claude-code");
    }
    println!();
    open(&r.repo, &Given { limit: (r.dollars > 0.0).then(|| r.dollars.to_string()), github: Some(r.github), page: true, ..Given::default() })
}

fn who(folder: &Path, choices: &[String]) -> Res<()> {
    let (repo, home) = home_of(folder, &projects())?;
    private_dir(&home)?;
    for c in choices {
        let (job, who) = c.split_once('=').filter(|(j, _)| !j.is_empty()).ok_or("a choice looks like build=opus")?;
        models::choose(&home, job, who, &models::agents_file())?;
    }
    println!("Who does what on {}:", repo.display());
    for (job, m) in models::models(&home)?.as_object().into_iter().flatten() {
        println!("  {job:<8}{:<28}at most {} a call", s(m, "who"), dollars(m["usd"].as_f64().unwrap_or(0.0)));
    }
    Ok(())
}
fn list() {
    let open: Vec<Value> = std::fs::read_dir(projects()).into_iter().flatten().flatten().filter_map(|d| open_at(&d.path())).collect();
    if open.is_empty() {
        println!("No workshop is open.");
    }
    for o in open {
        println!("{}\n  {}", s(&o, "repo"), s(&o, "url"));
    }
}
fn show_demo(g: &Given) -> Res<()> {
    let limit = match (&g.with, g.dollars()?) {
        (None, _) => None,
        (Some(w), l) if w == "claude" && l > 0.0 && !g.headless => Some(l),
        _ => return Err("Real agents cost money: say `--with claude --limit <dollars>`, and decide yourself on the page (no --headless).".into()),
    };
    on_stop();
    demo::demo(g.headless, limit, g.page, &STOPPED)
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // What the workshop starts of itself.
    let rest = |n: usize| args.get(n).cloned().unwrap_or_default();
    let own = match args.first().map(String::as_str) {
        Some("engine") => Some(run::engine(&rest(1), &rest(2), &rest(3), &rest(4), rest(5) == "text")),
        Some("neuron") => Some(neurons::neuron(&args[1..])),
        Some("scripted") => Some(scripted::claude(&args[1..])),
        Some("read-only") => exit(agent::guard(&rest(1))),
        _ => None,
    };
    if let Some(done) = own {
        return done.unwrap_or_else(|e| fail(e));
    }
    if args.first().is_some_and(|a| ["help", "--help", "-h"].contains(&a.as_str())) {
        return println!("{USAGE}");
    }
    if args.first().is_some_and(|a| a == "--version") {
        return println!("neuron-workshop {}", env!("CARGO_PKG_VERSION"));
    }
    if args.is_empty() {
        fail(USAGE)
    }
    let what = args.remove(0);
    let g = given(args).unwrap_or_else(|e| fail(format!("{e}\n\n{USAGE}")));
    let alone = ["list", "demo"].contains(&what.as_str());
    if alone != g.words.is_empty() || (g.words.len() > 1 && what != "models") {
        fail(USAGE)
    }
    let folder = g.words.first().map(PathBuf::from).unwrap_or_default();
    let done = match what.as_str() {
        "start" => begin(&folder),
        "open" if g.stay => stay(&folder, &g),
        "open" => open(&folder, &g),
        "close" => close(&folder, &g),
        "publish" | "latest" => trade(&what, &folder, &g),
        "models" => who(&folder, &g.words[1..]),
        "watch" => workshop_tui::watch::run(&user(), &folder, Duration::from_secs(10)).map_err(|e| e.to_string()),
        "board" => workshop_tui::board_text(&user(), &folder).map(|t| print!("{t}")).map_err(|e| e.to_string()),
        "list" => {
            list();
            Ok(())
        }
        "demo" => show_demo(&g),
        _ => fail(USAGE),
    };
    done.unwrap_or_else(|e| fail(e))
}
