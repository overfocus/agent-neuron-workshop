//! Holds the project's tests when the workshop runs them: an agent wrote part of what runs there. The engine does it, for any
//! program on any computer it knows (agent-neuron's decisions 0018, 0047 and 0050), so it does not matter which agent wrote it.
//!
//! They write in the card's folder and a temporary one, read those, the project's git data and the tools installed here, and
//! reach programs on this computer and no other. `tests.json`, in our folder for the project, adds to it or turns it off. It is
//! never read from the project: an agent writes there.
//!
//! It holds what the workshop runs, and not what an agent runs by itself, nor `setup` and `npm ci`, which need the network.
use crate::home::{private_dir, user};
use crate::util::{RUN_MS, Ran, Res, Stop, git, random_hex, run_as};
use regex::Regex;
use rust_engine::{confine::Confine, net::May};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

pub const FILE: &str = "tests.json";
const KEYS: [&str; 3] = ["off", "read", "write"];
/// Where tools are, besides what every held program may read.
const TOOLS: [&str; 5] = ["/opt/homebrew", "/usr/local", "/home/linuxbrew/.linuxbrew", "/Library/Developer/CommandLineTools", "/Applications/Xcode.app"];
/// Where languages keep themselves in a home folder, which is closed otherwise. Of Cargo's not all: its login is there too.
const IN_HOME: [&str; 16] = [
    ".cargo/bin",
    ".cargo/registry",
    ".cargo/git",
    ".cargo/config.toml",
    ".rustup",
    ".nvm",
    ".fnm",
    ".local/share/fnm",
    ".volta",
    ".asdf",
    ".local/share/mise",
    ".pyenv",
    ".rbenv",
    ".bun",
    ".deno",
    ".sdkman",
];
/// What the workshop or an agent needs, and a test does not.
const SECRETS: [&str; 7] = ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CODE_OAUTH_TOKEN", "GH_TOKEN", "GITHUB_TOKEN", "SSH_AUTH_SOCK", "WORKSHOP"];
/// How a refusal reads in what a program prints. A guess: it only adds a sentence, or has the tests written again.
static REFUSED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"EPERM|EACCES|ENOTFOUND|(?i:operation not permitted|permission denied|could not resolve host)").unwrap());

#[derive(Debug, Clone, Default, PartialEq)]
struct More {
    off: bool,
    read: Vec<String>,
    write: Vec<String>,
}
fn more(home: &Path) -> Res<More> {
    let file = home.join(FILE);
    let wrong = |what: &str| format!("{}: {what}", file.display());
    let said: Value = match fs::read(&file) {
        Ok(text) => serde_json::from_slice(&text).map_err(|e| wrong(&format!("not JSON: {e}")))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(e) => return Err(wrong(&e.to_string())),
    };
    let map = said.as_object().ok_or_else(|| wrong("it must be an object"))?;
    if let Some(odd) = map.keys().find(|k| !KEYS.contains(&k.as_str())) {
        return Err(wrong(&format!("not known: {odd}. It may have {}", KEYS.join(", "))));
    }
    let list = |key: &str| -> Res<Vec<String>> {
        let Some(said) = map.get(key) else { return Ok(vec![]) };
        let all = said.as_array().ok_or_else(|| wrong(&format!("`{key}` must be a list of folders or files")))?;
        all.iter()
            .map(|p| {
                let p = p.as_str().unwrap_or("");
                let at = p.strip_prefix("~/").map_or_else(|| PathBuf::from(p), |rest| user().join(rest));
                match at.is_absolute() {
                    false => Err(wrong(&format!("in `{key}`, a path begins with / or ~/. It was: \"{p}\""))),
                    true if !at.exists() => Err(wrong(&format!("in `{key}`, {p} is not there"))),
                    true => Ok(at.to_string_lossy().into_owned()),
                }
            })
            .collect()
    };
    match map.get("off") {
        None | Some(Value::Bool(_)) => Ok(More { off: map.get("off") == Some(&json!(true)), read: list("read")?, write: list("write")? }),
        Some(_) => Err(wrong("`off` must be true or false")),
    }
}

/// How this project's tests are run here, in a sentence for its person. An error if `tests.json` cannot be used.
pub fn says(home: &Path) -> Res<String> {
    let file = home.join(FILE).display().to_string();
    Ok(if more(home)?.off {
        format!("Tests are not held: {file} turns that off.")
    } else if let Err(why) = Confine::supported() {
        format!("Tests are not held on this computer, and can touch what you can: {why}")
    } else {
        "Tests the workshop runs are held to the project: no other file of yours, no other computer.".into()
    })
}

/// What it may read is seen once for each list of tools: the engine keeps where a path led, and says things once.
static HOLDS: Mutex<Option<Confine>> = Mutex::new(None);
fn confine(temp: &Path) -> Res<Confine> {
    let mut held = HOLDS.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(c) = held.as_ref() {
        return Ok(c.clone());
    }
    let tools: Vec<PathBuf> = TOOLS.iter().map(PathBuf::from).chain(IN_HOME.iter().map(|p| user().join(p))).filter(|p| p.exists()).collect();
    let file = temp.join("confine.json");
    fs::write(&file, json!({"version": 0, "tools": tools}).to_string()).map_err(|e| format!("{}: {e}", file.display()))?;
    let c = Confine::load(&file.to_string_lossy())?;
    let _ = fs::remove_file(&file);
    *held = Some(c.clone());
    Ok(c)
}

/// A folder that is gone when this is dropped.
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub struct Tested {
    pub ran: Ran,
    /// They failed, and it looks as if it was for what they may not touch.
    pub refused: bool,
}

/// Runs tests of the project in `cwd`, held unless its person said otherwise. `home` is our folder for the project.
pub fn test(home: &Path, cwd: &Path, command: &[String], stop: &Stop) -> Res<Tested> {
    let more = more(home)?;
    if more.off || Confine::supported().is_err() {
        return Ok(Tested { ran: run_as(cwd, command, command, RUN_MS, stop, false, |_| Ok(()))?, refused: false });
    }
    // Not in our own folder: the path of a socket has room for about a hundred letters.
    let temp = Temp(std::env::temp_dir().join(format!("nw-{}", random_hex(4))));
    private_dir(&temp.0)?;
    let (own, tmp) = (temp.0.join("home"), temp.0.join("tmp"));
    for d in [&own, &tmp] {
        private_dir(d)?;
    }
    let confine = confine(&temp.0)?;
    // A test that commits needs a name, and yours is in a file it may not read.
    fs::write(own.join(".gitconfig"), "[user]\n\tname = Tests\n\temail = tests@localhost\n").map_err(|e| e.to_string())?;
    let text = |p: &Path| p.to_string_lossy().into_owned();
    let mut write = vec![text(cwd), text(&own), text(&tmp)];
    write.extend(more.write);
    let mut read = write.clone();
    read.push(git(cwd, &["rev-parse", "--path-format=absolute", "--git-common-dir"])?);
    read.extend(more.read);
    let here = vec!["localhost:*".to_string()];
    let may = May { read, write, connect: here.clone(), listen: here };
    let held = confine.wrap("tests", command, cwd, Some(&may))?;
    // Which repository this folder belongs to is in a file in it. Rewritten, git would run what another one says, unheld.
    let link = cwd.join(".git");
    let was = link.is_file().then(|| fs::read(&link)).transpose().map_err(|e| e.to_string())?;
    let mut ran = run_as(cwd, command, &held.cmd, RUN_MS, stop, true, |c| {
        c.env("HOME", &own).env("TMPDIR", &tmp);
        // Apple's git and compilers keep a cache where TMPDIR does not reach, and complain of it on every call.
        c.env("xcrun_db", tmp.join("xcrun_db"));
        for name in SECRETS {
            c.env_remove(name);
        }
        for (name, at) in [("CARGO_HOME", ".cargo"), ("RUSTUP_HOME", ".rustup")] {
            if std::env::var_os(name).is_none() && user().join(at).exists() {
                c.env(name, user().join(at));
            }
        }
        held.on(c).map_err(|e| format!("the tests could not be held: {e}"))
    });
    if let Some(was) = was
        && !(fs::symlink_metadata(&link).is_ok_and(|m| m.is_file()) && fs::read(&link).is_ok_and(|now| now == was))
    {
        let _ = fs::remove_file(&link).or_else(|_| fs::remove_dir_all(&link));
        fs::write(&link, was).map_err(|e| format!("{}: {e}", link.display()))?;
        ran = Err("the tests rewrote .git, which says what repository this folder belongs to. It was put back".into());
    }
    let mut ran = ran?;
    let refused = !ran.ok && REFUSED.is_match(&ran.why);
    if !ran.ok {
        // Always said: a program does not always print why it was refused something.
        ran.why += &format!("\nThe workshop held these tests to the project's folder and this computer. If they need another folder, only a person can add it, in {}.", home.join(FILE).display());
    }
    Ok(Tested { ran, refused })
}
