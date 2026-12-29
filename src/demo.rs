//! A workshop on a made-up project. Nothing of yours is touched, and it is free unless you say --with claude.
use crate::home::{private_dir, root};
use crate::scripted::{scripted, until};
use crate::server::Page;
use crate::util::{Res, dollars, git, on_path, s, sleep, uuid};
use crate::workshop::{Options, Workshop};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub fn demo(headless: bool, limit: Option<f64>, open: bool, stopped: &'static AtomicBool) -> Res<()> {
    let real = limit.is_some();
    // A paid run is kept.
    let dir = if real { root() } else { std::env::temp_dir() }.join(format!("workshop-{}", &uuid()[..8]));
    private_dir(&dir)?;
    let (repo, mut claude) = scripted(&dir, if headless { 0.05 } else { 1.0 })?;
    let mut o = Options { repo, home: dir.join("home"), ..Options::default() };
    if let Some(limit) = limit {
        claude = vec![on_path("claude").ok_or("claude is not installed")?.to_string_lossy().into()];
        o.limit = limit;
        o.total = Some(limit);
    }
    o.claude = claude;
    let w = Workshop::open(o)?;
    let done = if headless { story(&w) } else { show(&w, real, open, stopped, &dir.to_string_lossy()) };
    w.close();
    if real {
        println!("It cost {}, as Claude Code counts it. The project: {}", dollars(w.spent(None)), w.repo.display());
    } else {
        let _ = std::fs::remove_dir_all(&dir);
    }
    done
}

fn show(w: &Arc<Workshop>, real: bool, open: bool, stopped: &AtomicBool, dir: &str) -> Res<()> {
    let page = Page::serve(w.clone(), if real { "A made-up project, REAL agents." } else { "A made-up project, scripted agents, pretend costs." })?;
    let after = if real { format!(". Everything stays in {dir}") } else { " and removes the made-up project".into() };
    println!("\nThe workshop: {}\n\nTry the idea \"let friends split a bill\". Ctrl-C closes it{after}.\n", page.url);
    if open {
        crate::home::browse(&page.url);
    }
    while !w.over() && !stopped.load(Ordering::SeqCst) {
        sleep(50);
    }
    page.close();
    Ok(())
}

/// A scripted person decides, and the story is printed.
fn story(w: &Arc<Workshop>) -> Res<()> {
    let mut was: HashMap<String, i64> = HashMap::new();
    let mut tell = || {
        for c in w.cards() {
            let (id, turn) = (s(&c, "id").to_string(), c["turn"].as_i64().unwrap_or(0));
            if was.insert(id.clone(), turn) != Some(turn) {
                println!("  {id} {:<9} {}", s(&c, "column"), s(&c, "title"));
                if !s(&c, "why").is_empty() {
                    println!("                 {}", s(&c, "why"));
                }
            }
        }
    };
    let press = |id: &str, option: &str, words: &str| {
        if w.choose(id, option).is_ok() {
            println!("you: {words}");
        }
    };
    println!("you: Let friends split a bill");
    w.idea("Let friends split a bill");
    let idea = until(60_000, || Some(w.card("i1")).filter(|i| i["column"] == "Asking")).ok_or("the planner asked nothing")?;
    println!("the planner asks: {}", s(&idea["asking"], "why"));
    until(5_000, || w.choose("i1", "option0").ok());
    println!("you: The first person");
    until(60_000, || (w.cards().len() == 3).then_some(())).ok_or("the planner made no cards")?;
    println!("you: start all three");
    for c in w.cards() {
        w.go(s(&c, "id"), "ready");
    }
    until(60_000, || {
        tell();
        let cards = w.cards();
        for c in &cards {
            let id = s(c, "id");
            match s(c, "column") {
                "Approve" => press(id, "land", &format!("merge {id}")),
                "Stuck" => press(id, "again", &format!("start {id} again")),
                _ => {}
            }
        }
        (cards.iter().filter(|c| c["column"] == "Done").count() == 3).then_some(())
    })
    .ok_or("the cards were not merged in a minute")?;
    println!("\nThe branch \"{}\" of the made-up project:\n{}\n\nmain: {}", w.branch, git(&w.repo, &["log", "--graph", "--format=%s", &w.branch])?, git(&w.repo, &["log", "--format=%s", "main"])?);
    Ok(())
}
