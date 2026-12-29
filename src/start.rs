//! `neuron-workshop start`: from a folder to an open workshop, by questions, for someone who may never have used git. What is
//! there already is not asked again, so it can be stopped anywhere and run again.
//!
//!   - Nothing is saved, written or sent before a yes to a question that says what.
//!   - What looks like a secret is held back from the first version, and looked for once more before anything goes to GitHub.
//!   - GitHub is optional, and private unless you say public. It signs you in with `gh auth login`, which it does not read.
use crate::github::{HELPER, LABEL, slug_of};
use crate::project::{FILE, project, test_command};
use crate::util::{Res, git, head, on_path, output, paths, s};
use regex::Regex;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

const BIG: u64 = 50 * 1024 * 1024;
const IGNORE: &str = ".DS_Store\n.env\n.env.*\n!.env.example\nnode_modules/\ntarget/\nbuild/\n__pycache__/\n";

/// Why a file should not be saved in the project's history, if it should not.
pub fn hold_back(repo: &Path, file: &str) -> Option<&'static str> {
    static NAME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(^|/)(\.env(\.[^/]+)?|[^/]+\.(pem|key|p12|pfx|jks|keystore)|id_(rsa|dsa|ecdsa|ed25519)|\.npmrc|\.netrc|\.pypirc|credentials(\.json)?|secrets?\.(json|ya?ml|toml)|service-account[^/]*\.json)$").unwrap()
    });
    static EXAMPLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\.(example|sample|template|dist)$").unwrap());
    static TEXT: LazyLock<regex::bytes::Regex> = LazyLock::new(|| {
        regex::bytes::Regex::new(
            r"-----BEGIN [A-Z ]*PRIVATE KEY-----|\bAKIA[0-9A-Z]{16}\b|\bgh[pousr]_[A-Za-z0-9]{36}|\bgithub_pat_\w{40,}|\bsk-(ant|proj)-[\w-]{20,}|\bxox[abprs]-[\w-]{10,}|\bAIza[\w-]{35}",
        )
        .unwrap()
    });
    if file.ends_with('/') {
        return Some("a project of its own");
    }
    if NAME.is_match(file) && !EXAMPLE.is_match(file) {
        return Some("looks like a secret");
    }
    let at = repo.join(file);
    let about = fs::symlink_metadata(&at).ok().filter(|m| m.is_file())?;
    if about.len() > BIG {
        return Some("too big for GitHub");
    }
    (about.len() < 1 << 20 && fs::read(&at).is_ok_and(|b| TEXT.is_match(&b))).then_some("has a key in it")
}

/// How a project that is not npm is most likely tested, by what lies in it.
pub fn guess(repo: &Path) -> Option<Value> {
    let has = |f: &str| repo.join(f).exists();
    if has("Cargo.toml") {
        return Some(json!({"test": "cargo test", "run": ["cargo"]}));
    }
    if has("go.mod") {
        return Some(json!({"test": "go test ./...", "run": ["go"]}));
    }
    if fs::read_to_string(repo.join("Makefile")).is_ok_and(|m| Regex::new(r"(?m)^test\s*:").unwrap().is_match(&m)) {
        return Some(json!({"test": "make test", "run": ["make"], "locked": ["Makefile"]}));
    }
    (has("pyproject.toml") || has("pytest.ini")).then(|| json!({"test": "python3 -m pytest", "run": ["python3"]}))
}

/// Who is asked.
pub trait Person {
    /// `or` is what Enter means.
    fn ask(&mut self, question: &str, or: &str) -> String;
    fn say(&mut self, line: &str);
    /// Runs a program that talks to the person itself; whether it went well.
    fn hand(&mut self, words: &[&str]) -> bool;
    fn yes(&mut self, question: &str, or: &str) -> bool {
        self.ask(&format!("{question} (y/n)"), or).to_lowercase().starts_with('y')
    }
}
/// How to open what was set up.
#[derive(Debug, PartialEq)]
pub struct Ready {
    pub repo: PathBuf,
    pub dollars: f64,
    pub github: bool,
}

fn gh(dir: &Path, args: &[&str]) -> (bool, String, String) {
    output(dir, "gh", args, None, 120_000).unwrap_or_else(|e| (false, String::new(), e))
}
fn plural<'a>(n: usize, one: &'a str, more: &'a str) -> &'a str {
    if n == 1 { one } else { more }
}
fn listed(held: &[(String, &str)]) -> String {
    held.iter().map(|(f, why)| format!("  {f}  {why}")).collect::<Vec<_>>().join("\n")
}
fn held_in(dir: &Path, files: &[String]) -> Vec<(String, &'static str)> {
    files.iter().filter_map(|f| Some((f.clone(), hold_back(dir, f)?))).collect()
}

/// None: it was stopped, and the person was told why.
pub fn start(folder: &Path, p: &mut impl Person) -> Res<Option<Ready>> {
    macro_rules! stop {
        ($($why:tt)*) => {{ p.say(&format!($($why)*)); return Ok(None); }};
    }
    let mac = cfg!(target_os = "macos");
    if on_path("git").is_none() || git(Path::new("/"), &["--version"]).is_err() {
        stop!("git is not installed. {}, then start again.", if mac { "Run `xcode-select --install`" } else { "Get it from https://git-scm.com" });
    }
    if !folder.exists() {
        let at = std::path::absolute(folder).map_err(|e| e.to_string())?;
        if !p.yes(&format!("There is no folder {}. Make it?", at.display()), "y") {
            stop!("Nothing was done.");
        }
        fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", at.display()))?;
    }
    let mut dir = fs::canonicalize(folder).map_err(|e| e.to_string())?;

    // 1. A history of its own.
    if let Ok(top) = git(&dir, &["rev-parse", "--show-toplevel"]) {
        let top = PathBuf::from(top);
        if top != dir {
            p.say(&format!("{} is part of the project {}, so that is what the workshop works on.", dir.display(), top.display()));
        }
        dir = top;
    } else {
        if fs::canonicalize(crate::home::user()).is_ok_and(|home| home.starts_with(&dir)) {
            stop!("{} holds more than one project. Make a folder for this one, and start there.", dir.display());
        }
        p.say("The workshop works on a saved history of your project, so that you can always go back. That is kept with git, in this folder.");
        if !p.yes(&format!("Keep a history of {}?", dir.display()), "y") {
            stop!("Nothing was done.");
        }
        git(&dir, &["init", "-q", "-b", "main"])?;
    }
    let dir = dir.as_path();
    let git = |args: &[&str]| git(dir, args);
    let tried = |args: &[&str]| git(args).unwrap_or_default();

    // 2. GitHub: asked first, because it knows an address for the history that is not your own.
    let origin = tried(&["remote", "get-url", "origin"]);
    let slug = slug_of(&origin);
    let mut signed = gh(dir, &["auth", "status"]).0;
    let mut github = slug.is_some();
    if !origin.is_empty() && slug.is_none() {
        p.say("Your project is kept somewhere other than GitHub, so issues and publishing are left out.");
    } else if slug.is_none() {
        github = p.yes("Do you want it on GitHub too, for issues and to publish? You can do that later", "n");
    }
    if github && !signed {
        if on_path("gh").is_none() {
            p.say(&format!(
                "That needs GitHub's own program, gh: {}https://cli.github.com. Going on without GitHub: run this again when you have it.",
                if mac { "`brew install gh`, or " } else { "" }
            ));
        } else if p.yes("You are not signed in to GitHub here. Sign in now?", "y") {
            signed = p.hand(&["gh", "auth", "login", "--hostname", "github.com"]) && gh(dir, &["auth", "status"]).0;
        }
        if !signed {
            github = false;
            p.say("Going on without GitHub for now.");
        }
    }

    // 3. The name on what is saved.
    let (named, reached) = (!tried(&["config", "user.name"]).is_empty(), !tried(&["config", "user.email"]).is_empty());
    if !named || !reached {
        let me: Value = if signed { serde_json::from_str(&gh(dir, &["api", "user"]).1).unwrap_or(Value::Null) } else { Value::Null };
        p.say("Everything that is saved carries a name and an e-mail address. Whoever can see the project can see both.");
        if !named {
            let name = p.ask("Your name, or any name", s(&me, "login"));
            if name.is_empty() {
                stop!("It needs a name. Start again when you have one.");
            }
            git(&["config", "user.name", &name])?;
        }
        if !reached {
            let hidden = me["id"].as_i64().map(|id| format!("{id}+{}@users.noreply.github.com", s(&me, "login")));
            let email = p.ask(if hidden.is_some() { "Your address. Press Enter for one from GitHub that hides yours" } else { "Your address" }, hidden.as_deref().unwrap_or(""));
            if !Regex::new(r"^\S+@\S+$").unwrap().is_match(&email) {
                stop!("That is not an e-mail address. Start again when you have one.");
            }
            git(&["config", "user.email", &email])?;
        }
    }

    // 4. How it is tested. Written before the first version, so that it is in it.
    let has = |f: &str| dir.join(f).exists();
    if !has(FILE) && !has("package.json") {
        let likely = guess(dir);
        let first = likely.as_ref().map_or("", |l| s(l, "test"));
        let test = p.ask(if likely.is_some() { "What runs your tests?" } else { "What runs your tests? For example `make test`. Leave it empty for JavaScript, or if you do not know yet" }, first);
        if !test.is_empty() {
            let own = likely.as_ref().filter(|_| test == first).cloned().unwrap_or_else(|| json!({"test": test, "run": [test.split_whitespace().next()]}));
            let own = format!("{}\n", serde_json::to_string_pretty(&own).unwrap());
            // Read as the workshop will read it, before it is written.
            let feed = |args: &[&str], text: &str| output(dir, "git", args, Some(text), 20_000).map(|r| r.1.trim().to_string());
            let blob = feed(&["hash-object", "-w", "--stdin"], &own)?;
            let tree = feed(&["mktree"], &format!("100644 blob {blob}\t{FILE}\n"))?;
            if let Err(e) = project(dir, &tree) {
                stop!("{e}\nPut it in a script, and name the script. Then start again.");
            }
            p.say(&format!("This goes into {FILE}, which says what agents may run here:\n{}", own.trim()));
            if !p.yes("Is that right?", "y") {
                stop!("Then write {FILE} yourself, as docs/LANGUAGES.md says, and start again.");
            }
            fs::write(dir.join(FILE), own).map_err(|e| e.to_string())?;
        }
    }

    // 5. The first version.
    if tried(&["rev-parse", "--verify", "-q", "HEAD"]).is_empty() {
        let ignore = dir.join(".gitignore");
        if !ignore.exists() {
            fs::write(&ignore, IGNORE).map_err(|e| e.to_string())?;
        }
        let list = || -> Res<Vec<String>> {
            let mut all = paths(dir, &["ls-files", "-co", "--exclude-standard", "-z"])?;
            all.sort();
            all.dedup();
            Ok(all)
        };
        let held = held_in(dir, &list()?);
        if !held.is_empty() {
            p.say(&format!("Held back, and written into .gitignore:\n{}", listed(&held)));
            let mut text = fs::read_to_string(&ignore).map_err(|e| e.to_string())?;
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            for (f, _) in &held {
                text.push('/');
                for c in f.chars() {
                    if "\\*?[]!# ".contains(c) {
                        text.push('\\');
                    }
                    text.push(c);
                }
                text.push('\n');
            }
            fs::write(&ignore, text).map_err(|e| e.to_string())?;
            for (f, _) in &held {
                if !tried(&["ls-files", "--", f]).is_empty() {
                    git(&["rm", "-rqf", "--cached", "--", f])?; // out of the list to save; the file stays
                }
            }
        }
        let files = list()?;
        let left: Vec<String> = held_in(dir, &files).into_iter().map(|h| h.0).collect();
        if !left.is_empty() {
            stop!("Nothing was saved: {} could not be held back. Move it out of the folder, then start again.", left.join(", "));
        }
        let shown: Vec<String> = files.iter().take(20).map(|f| format!("  {f}")).collect();
        let more = if files.len() > 20 { format!("\n  and {} more", files.len() - 20) } else { String::new() };
        p.say(&format!("The first version has {} {}:\n{}{more}", files.len(), plural(files.len(), "file", "files"), shown.join("\n")));
        if !p.yes("Save it?", "y") {
            stop!("Nothing was saved. Change what you like, then start again.");
        }
        git(&["add", "-A"])?;
        git(&["commit", "-q", "-m", "First version"])?;
    } else {
        if !tried(&["status", "--porcelain", "--", FILE]).is_empty() && p.yes(&format!("Save {FILE} in the history? The workshop reads it from there"), "y") {
            git(&["add", "--", FILE])?;
            git(&["commit", "-q", "-m", "How the project is tested", "--only", "--", FILE])?;
        }
        let loose = tried(&["status", "--porcelain"]).lines().count();
        if loose > 0 {
            p.say(&format!("{loose} {} not saved in the history yet. The workshop only sees what is.", plural(loose, "change is", "changes are")));
        }
    }
    let command = test_command(dir, "HEAD")?;
    p.say(&match &command {
        Some(c) => format!("Tests run with `{}`.", c.join(" ")),
        None => "It does not say how it is tested, so agents take it for JavaScript, and a merge is only tested with the new tests.".into(),
    });
    let cards = "refs/heads/workshop";
    if project(dir, "HEAD")?.is_some() && !tried(&["rev-parse", "--verify", "-q", cards]).is_empty() && project(dir, cards)?.is_none() {
        p.say(&format!("Your cards go into the branch \"workshop\", which does not have {FILE} yet: merge it there first."));
    }

    // 6. On GitHub.
    if github {
        github = on_github(dir, slug, p)?;
    }

    // 7. Money.
    let said = p.ask("How many dollars may the agents spend until you close it? With 0 you can look around, and none is asked", "0");
    let dollars = said.trim_start_matches('$').parse::<f64>().ok().filter(|d| d.is_finite() && *d >= 0.0);
    if dollars.is_none() {
        p.say("That is not a number of dollars, so it opens with 0.");
    }
    Ok(Some(Ready { repo: dir.into(), dollars: dollars.unwrap_or(0.0), github }))
}

fn on_github(dir: &Path, slug: Option<String>, p: &mut impl Person) -> Res<bool> {
    let git = |args: &[&str]| git(dir, args);
    let branch = git(&["symbolic-ref", "--short", "HEAD"]).unwrap_or_default();
    let empty = slug.as_ref().is_some_and(|slug| {
        let (ok, out, _) = gh(dir, &["repo", "view", slug, "--json", "defaultBranchRef"]);
        ok && serde_json::from_str::<Value>(&out).is_ok_and(|v| s(&v["defaultBranchRef"], "name").is_empty())
    });
    let mut at = slug.clone().unwrap_or_default();
    if slug.is_none() || empty {
        if branch.is_empty() || branch == "workshop" {
            p.say("Switch to your main branch first, then start again for GitHub.");
            return Ok(false);
        }
        let risky = held_in(dir, &paths(dir, &["ls-files", "-z"])?);
        if !risky.is_empty() {
            p.say(&format!("These are in your history, and would go to GitHub:\n{}", listed(&risky)));
            if !p.yes("Send them all the same?", "n") {
                p.say("Nothing was sent. Going on without GitHub.");
                return Ok(false);
            }
        }
        let count = git(&["rev-list", "--count", "HEAD"])?;
        let what = format!("the branch \"{branch}\", with {count} saved {},", if count == "1" { "version" } else { "versions" });
        let (ok, _, err) = if empty {
            if !p.yes(&format!("{at} is empty. Send {what} there?"), "y") {
                return Ok(false);
            }
            output(dir, "git", &["-c", HELPER, "push", "-q", "-u", "origin", &branch], None, 120_000)?
        } else {
            let folder = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let name = p.ask("What should it be called on GitHub?", &Regex::new(r"[^A-Za-z0-9_.-]+").unwrap().replace_all(&folder, "-"));
            let open = if p.ask("Who may see it: private (only you) or public (everyone)?", "private").to_lowercase().starts_with("pub") { "public" } else { "private" };
            if !p.yes(&format!("Make {name} on GitHub, {open}, and send {what} there?"), "y") {
                p.say("Nothing was sent. Going on without GitHub.");
                return Ok(false);
            }
            gh(dir, &["repo", "create", &name, &format!("--{open}"), "--source", &dir.to_string_lossy(), "--remote", "origin", "--push"])
        };
        let there = slug_of(&git(&["remote", "get-url", "origin"]).unwrap_or_default());
        let Some(there) = there.filter(|_| ok) else {
            p.say(&format!("GitHub said no: {}\nGoing on without GitHub. Start again to try it once more.", head(err.trim(), 400)));
            return Ok(false);
        };
        p.say(&format!("It is on GitHub: https://github.com/{there}"));
        at = there;
    }
    let (made, _, err) = gh(dir, &["label", "create", LABEL, "-R", &at, "--description", "The workshop may build this", "--color", "0B6E5A"]);
    if made {
        p.say(&format!("Put the label \"{LABEL}\" on an issue there, and it comes in as a card."));
    } else if !err.to_lowercase().contains("already exists") {
        p.say(&format!("The label \"{LABEL}\" could not be made. Make it yourself on GitHub: {}", head(err.trim(), 200)));
    }
    Ok(true)
}
