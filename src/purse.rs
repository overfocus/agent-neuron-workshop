//! What was spent, and on what. Each call of an agent is a file: written with its cap before the call starts, and settled
//! with its cost when it is over. So a call that is still running, or that died without saying what it cost, counts as its
//! whole cap.
use crate::util::{Res, dollars, now, read_json, s, save_json, sleep, uuid};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

/// Less than this buys no useful answer, in dollars.
pub const LEAST: f64 = 0.05;

fn calls(home: &Path) -> Vec<Value> {
    let Ok(dir) = fs::read_dir(home.join("spent")) else { return Vec::new() };
    dir.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).filter_map(|p| read_json(&p)).collect()
}
/// Dollars spent on a card (or on "plan"); on everything, without a name.
pub fn spent(home: &Path, who: Option<&str>) -> f64 {
    calls(home).iter().filter(|c| who.is_none_or(|w| s(c, "who") == w)).map(|c| c["usd"].as_f64().or(c["cap"].as_f64()).unwrap_or(0.0)).sum::<f64>() + 0.0 // the sum of nothing is -0.0
}
/// The part of that which is only set aside: the caps of calls that have not said what they cost.
pub fn held(home: &Path, who: Option<&str>) -> f64 {
    calls(home).iter().filter(|c| who.is_none_or(|w| s(c, "who") == w) && c["usd"].is_null()).filter_map(|c| c["cap"].as_f64()).sum::<f64>() + 0.0
}
/// What is known of an agent's session: who ran it, and what it had cost.
pub fn session(home: &Path, id: &str) -> Option<Value> {
    calls(home).into_iter().find(|c| c["session"] == id)
}

/// Reviewers are asked at the same time, so one at a time looks at what is left.
fn alone<T>(home: &Path, f: impl FnOnce() -> Res<T>) -> Res<T> {
    let lock = home.join("spent/lock");
    fs::create_dir_all(home.join("spent")).map_err(|e| e.to_string())?;
    while let Err(e) = fs::create_dir(&lock) {
        if e.kind() != std::io::ErrorKind::AlreadyExists {
            return Err(e.to_string());
        }
        let old = fs::metadata(&lock).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        if old.is_some_and(|t| t.as_secs() >= 5) {
            let _ = fs::remove_dir(&lock);
        }
        sleep(10);
    }
    let done = f();
    let _ = fs::remove_dir(&lock);
    done
}

#[derive(Default)]
pub struct Want<'a> {
    pub who: &'a str,
    pub job: &'a str,
    pub by: &'a str,
    pub cap: f64,
    pub limit: Option<f64>,
    pub total: Option<f64>,
    /// It costs nothing, so no limit stops it.
    pub free: bool,
}

/// Sets money aside for one call: the least of its own cap, what the card has left and what the whole workshop has left.
/// The answer is the call's id and its cap, or why there is too little.
pub fn take(home: &Path, w: &Want) -> Res<(String, f64)> {
    alone(home, || {
        let id = format!("{}-{}", now(), uuid());
        let mut cap = 0.0;
        if !w.free {
            let left = w.limit.map_or(f64::INFINITY, |l| l - spent(home, Some(w.who)));
            let all = w.total.map_or(f64::INFINITY, |t| t - spent(home, None));
            cap = (w.cap.min(left).min(all) * 100.0 + 1e-6).floor() / 100.0;
            if cap < LEAST {
                return Err(if all < left {
                    format!("the workshop has reached its limit of {}", dollars(w.total.unwrap_or(0.0)))
                } else {
                    format!("{} has reached its limit of {}", w.who, dollars(w.limit.unwrap_or(0.0)))
                });
            }
        }
        save_json(&home.join(format!("spent/{id}.json")), &json!({"who": w.who, "job": w.job, "by": w.by, "cap": cap}))?;
        Ok((id, cap))
    })
}

/// `total` is what the agent says the session has cost; one that was resumed counts what came before it.
pub fn settle(home: &Path, id: &str, total: f64, name: &str, resumed: Option<&str>) -> Res<()> {
    let file = home.join(format!("spent/{id}.json"));
    let before = resumed.and_then(|r| session(home, r)).and_then(|c| c["total"].as_f64()).unwrap_or(0.0);
    let mut call = read_json(&file).ok_or("the note of this call is gone")?;
    call["usd"] = json!(if total >= before { total - before } else { total });
    call["total"] = json!(total);
    call["session"] = json!(name);
    save_json(&file, &call)
}
/// What a call cost, once it is settled.
pub fn cost(home: &Path, id: &str) -> f64 {
    read_json(&home.join(format!("spent/{id}.json"))).and_then(|c| c["usd"].as_f64()).unwrap_or(0.0)
}
