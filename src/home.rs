//! The workshop on a project of yours. Each project has one folder of ours, found by where the project is: so the same
//! command opens it the first time, and later goes on where it was closed.
use crate::github::{self, GitHub};
use crate::purse::spent;
use crate::server::Page;
use crate::util::{Res, git, read_json, s, save};
use crate::workshop::{Options, Workshop};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;

static EXE: OnceLock<PathBuf> = OnceLock::new();
/// This program: every neuron of a run is another process of it.
pub fn exe() -> PathBuf {
    EXE.get_or_init(|| std::env::current_exe().expect("this program has a place")).clone()
}
/// For a test, which is another program.
pub fn use_exe(path: &str) {
    let _ = EXE.set(path.into());
}
pub fn user() -> PathBuf {
    std::env::var_os("HOME").unwrap_or_default().into()
}
pub fn root() -> PathBuf {
    user().join(".agent-neuron-workshop")
}
pub fn projects() -> PathBuf {
    root().join("projects")
}
/// A folder that only you may read.
pub fn private_dir(dir: &Path) -> Res<()> {
    fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).map_err(|e| format!("{}: {e}", dir.display()))
}
fn write(file: &Path, value: &Value) -> Res<()> {
    let new = PathBuf::from(format!("{}.new", file.display()));
    // Made with nothing in it first, so that its address is never there for others to read.
    fs::write(&new, "").and_then(|_| fs::set_permissions(&new, fs::Permissions::from_mode(0o600))).map_err(|e| e.to_string())?;
    save(file, &value.to_string())
}
fn alive(pid: i32) -> bool {
    pid > 0 && (unsafe { libc::kill(pid, 0) } == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM))
}

/// The project that `folder` is in, and our folder for it.
pub fn home_of(folder: &Path, projects: &Path) -> Res<(PathBuf, PathBuf)> {
    let repo = git(folder, &["rev-parse", "--show-toplevel"]).map_err(|_| format!("{} is not in a git repository", folder.display()))?;
    let hash: String = Sha256::digest(repo.as_bytes()).iter().take(4).map(|b| format!("{b:02x}")).collect();
    let name = repo.rsplit('/').next().unwrap_or("").to_string();
    Ok((repo.into(), projects.join(format!("{name}-{hash}"))))
}
/// Where a workshop is open, if one is: { pid, url, repo }. After a crash the file is still there, and nobody is.
pub fn open_at(home: &Path) -> Option<Value> {
    read_json(&home.join("open.json")).filter(|o| alive(o["pid"].as_i64().unwrap_or(0) as i32))
}

#[derive(Clone)]
pub struct Open {
    /// Anywhere in a checkout of the project.
    pub folder: PathBuf,
    pub claude: Vec<String>,
    /// What the agents may spend from now until it is closed; with 0 they are not asked.
    pub dollars: f64,
    /// The project branch, chosen the first time.
    pub branch: Option<String>,
    /// Take issues in and let a person publish. Remembered; false forgets it.
    pub github: Option<bool>,
    pub projects: PathBuf,
    pub agents: PathBuf,
    /// What tells you that the run asks you something, and whether it may say what.
    pub notify: Option<PathBuf>,
    pub notify_text: bool,
}
pub struct Project {
    pub w: Arc<Workshop>,
    pub page: Arc<Page>,
    pub home: PathBuf,
    pub again: bool,
    tidy: JoinHandle<()>,
}
impl Project {
    /// Returns once it is closed and nothing says any more that it is open.
    pub fn wait(self) {
        let _ = self.tidy.join();
    }
}

pub fn open_project(o: Open) -> Res<Project> {
    let (repo, home) = home_of(&o.folder, &o.projects)?;
    git(&repo, &["rev-parse", "--verify", "-q", "HEAD"]).map_err(|_| format!("{} has no commit yet: the workshop starts from one", repo.display()))?;
    private_dir(&home)?;
    crate::hold::says(&home)?; // a file that cannot be used is said now, and not when a card is half done
    let known = read_json(&home.join("project.json"));
    let was = known.as_ref().map(|k| s(k, "branch").to_string());
    if let (Some(was), Some(branch)) = (&was, &o.branch)
        && was != branch
    {
        return Err(format!("this project's cards go into \"{was}\": that was chosen the first time"));
    }
    let branch = was.or(o.branch).unwrap_or("workshop".into());
    let github = o.github.unwrap_or(known.as_ref().is_some_and(|k| k["github"] == true));
    if let Some(other) = open_at(&home) {
        return Err(format!("it is open already: {}", s(&other, "url")));
    }
    // `open.json` says where an open workshop is, for a program that wants to use it. It holds the page's token.
    let open = home.join("open.json");
    let total = Some(spent(&home, None) + o.dollars);
    let w =
        Workshop::open(Options { repo, home: home.clone(), branch: branch.clone(), claude: o.claude, total, agents: o.agents, notify: o.notify, notify_text: o.notify_text, ..Options::default() })?;
    let ready = || -> Res<Arc<Page>> {
        if github {
            let hub = connect(&w).map_err(|e| format!("{e}. To open it without GitHub, add --no-github"))?;
            let _ = w.github.set(hub);
        }
        let page = Page::serve(w.clone(), if o.dollars > 0.0 { "" } else { "Look only: no money was given, so no agent is asked." })?;
        write(&home.join("project.json"), &json!({"repo": w.repo, "branch": branch, "github": github}))?;
        write(&open, &json!({"pid": std::process::id(), "url": page.url, "repo": w.repo})).inspect_err(|_| page.close())?;
        Ok(page)
    };
    let page = ready().inspect_err(|_| {
        if let Some(g) = w.github.get() {
            g.close()
        }
        w.close();
    })?;
    let (last, shown) = (w.clone(), page.clone());
    let tidy = std::thread::spawn(move || {
        last.wait();
        shown.close();
        if let Some(g) = last.github.get() {
            g.close()
        }
        let _ = fs::remove_file(open);
    });
    Ok(Project { w, page, home, again: known.is_some(), tidy })
}
fn connect(w: &Arc<Workshop>) -> Res<Arc<GitHub>> {
    let (seen, add) = (w.clone(), w.clone());
    github::connect(&w.repo, &w.home, &w.branch, Box::new(move || seen.cards()), Box::new(move |c| add.add(c)))
}
/// Opens a page in the browser, where we know how.
pub fn browse(url: &str) {
    if cfg!(target_os = "macos") {
        let _ = std::process::Command::new("open").arg(url).status();
    }
}
