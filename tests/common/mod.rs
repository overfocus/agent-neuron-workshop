//! What the tests share: made-up projects, an open workshop, and a made-up GitHub.
#![allow(dead_code)]
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Once};
use workshop::scripted::{scripted, until, write};
use workshop::util::{git, s, uuid};
use workshop::workshop::{Options, Workshop};

pub const EXE: &str = env!("CARGO_BIN_EXE_neuron-workshop");

/// A folder that is gone after the test.
pub struct Dir(pub PathBuf);
impl Dir {
    pub fn new() -> Dir {
        workshop::home::use_exe(EXE);
        let dir = std::env::temp_dir().join(format!("workshop-test-{}", &uuid()[..13]));
        fs::create_dir(&dir).unwrap();
        Dir(fs::canonicalize(dir).unwrap())
    }
    pub fn at(&self, p: &str) -> PathBuf {
        self.0.join(p)
    }
    pub fn put(&self, p: &str, text: &str) -> PathBuf {
        write(&self.at(p), text).unwrap();
        self.at(p)
    }
    pub fn program(&self, p: &str, text: &str) -> PathBuf {
        let at = self.put(p, text);
        fs::set_permissions(&at, fs::Permissions::from_mode(0o755)).unwrap();
        at
    }
    pub fn read(&self, p: &str) -> String {
        fs::read_to_string(self.at(p)).unwrap_or_default()
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
pub fn g(repo: &Path, args: &str) -> String {
    git(repo, &args.split(' ').collect::<Vec<_>>()).unwrap()
}
pub fn commit(repo: &Path, files: &[(&str, &str)], message: &str) -> String {
    for (f, text) in files {
        write(&repo.join(f), text).unwrap();
    }
    g(repo, "add -A");
    git(repo, &["commit", "-q", "--allow-empty", "-m", message]).unwrap();
    g(repo, "rev-parse HEAD")
}
pub fn has(text: &str, part: &str) {
    assert!(text.contains(part), "\"{part}\" is not in: {text}");
}

/// An open workshop, closed after the test.
pub struct Open {
    pub w: Arc<Workshop>,
    pub repo: PathBuf,
    pub home: PathBuf,
    pub claude: Vec<String>,
    pub dir: Dir,
}
impl Open {
    pub fn new() -> Open {
        Open::with(|_, _| {})
    }
    pub fn with(more: impl FnOnce(&mut Options, &Dir)) -> Open {
        let dir = Dir::new();
        let (repo, claude) = scripted(&dir.0, 0.01).unwrap();
        Open::on(dir, repo, claude, more)
    }
    pub fn on(dir: Dir, repo: PathBuf, claude: Vec<String>, more: impl FnOnce(&mut Options, &Dir)) -> Open {
        let home = dir.at("home");
        let mut o = Options { repo: repo.clone(), home: home.clone(), claude: claude.clone(), agents: dir.at("agents.json"), ..Options::default() };
        more(&mut o, &dir);
        Open { w: Workshop::open(o).unwrap(), repo, home, claude, dir }
    }
    pub fn again(&mut self) {
        self.w.close();
        self.w = Workshop::open(Options { repo: self.repo.clone(), home: self.home.clone(), claude: self.claude.clone(), agents: self.dir.at("agents.json"), ..Options::default() }).unwrap();
    }
    pub fn gets(&self, id: &str, column: &str) {
        gets(&self.w, id, column)
    }
    pub fn start(&self, title: &str) -> String {
        let n = self.w.cards().len();
        self.w.add(json!({"title": title}));
        until(10_000, || (self.w.cards().len() > n).then_some(())).unwrap();
        let id = s(self.w.cards().last().unwrap(), "id").to_string();
        self.w.go(&id, "ready");
        id
    }
    pub fn why(&self, id: &str) -> String {
        s(&self.w.card(id), "why").into()
    }
    /// Presses it as soon as it can be.
    pub fn press(&self, id: &str, option: &str) {
        until(10_000, || self.w.choose(id, option).ok()).unwrap_or_else(|| panic!("{id} cannot be answered with {option}: {}", self.w.card(id)));
    }
    pub fn buttons(&self, id: &str) -> Vec<String> {
        self.w.card(id)["asking"]["buttons"].as_array().unwrap().iter().map(|b| b[0].as_str().unwrap().into()).collect()
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        self.w.close();
    }
}
pub fn gets(w: &Workshop, id: &str, column: &str) {
    let there = until(40_000, || (w.card(id)["column"] == column).then_some(()));
    assert!(there.is_some(), "{id} is not in {column}: {} {}", w.card(id), w.log());
}

const GH: &str = r#"#!/bin/sh
# Whoever is asked looks upwards for the hub of its test, so that many tests can run at once.
d=$PWD; while [ ! -d "$d/hub" ]; do [ "$d" = / ] && exit 9; d=$(dirname "$d"); done; d=$d/hub
{ printf '%s\037' "$@"; printf '\036'; } >> "$d/asked"
case "$1 $2" in
  --version*) echo gh ;;
  'auth status') [ -e "$d/signed" ] ;;
  'api user') echo '{"login":"you","id":42}' ;;
  'repo view') echo "{\"defaultBranchRef\":{\"name\":\"$(cat "$d/base")\"},\"visibility\":\"PUBLIC\"}" ;;
  'label create') [ ! -e "$d/label" ] || { echo 'label with name "workshop" already exists' >&2; exit 1; }; : > "$d/label" ;;
  'repo create') git remote add origin "git@github.com:you/$3.git" && git push -q -u origin HEAD && echo "https://github.com/you/$3" ;;
  'api graphql') printf '{"data":{"viewer":{"login":"you"},"repository":{"found":{"pageInfo":{"hasNextPage":false},"nodes":%s}}}}' "$(cat "$d/issues")" ;;
  'pr list') if [ -e "$d/pr" ]; then echo '[{"number":12,"url":"https://github.com/example/bill/pull/12","isCrossRepository":false,"headRefOid":"'"$(git -C "$d/bare.git" rev-parse workshop)"'","statusCheckRollup":'"$(cat "$d/checks" 2>/dev/null || echo '[]')"'}]'; else echo '[]'; fi ;;
  'pr create') : > "$d/pr"; echo https://github.com/example/bill/pull/12 ;;
  'pr edit') ;;
  'run view') cat "$d/log" ;;
  'issue create') sleep 0.3; echo https://github.com/example/bill/issues/13 ;;
  *) exit 1 ;;
esac
"#;
const SSH: &str = r#"#!/bin/sh
d=$PWD; while [ ! -d "$d/hub" ]; do [ "$d" = / ] && exit 9; d=$(dirname "$d"); done
for c; do :; done
exec "${c%% *}" "$d/hub/bare.git"
"#;
/// A `gh` and an ssh that stay here, for every test of this program, and nobody's name for git.
fn fake_online() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let dir = std::env::temp_dir().join(format!("workshop-test-bin-{}", std::process::id()));
        let d = Dir(dir.clone());
        d.program("gh", GH);
        d.program("ssh-here", SSH);
        std::mem::forget(d);
        let path = format!("{}:{}", dir.display(), std::env::var("PATH").unwrap());
        // Every test of the file comes through here before it does anything else.
        unsafe {
            for (k, v) in
                [("PATH", path.as_str()), ("GIT_SSH_COMMAND", dir.join("ssh-here").to_str().unwrap()), ("GIT_SSH_VARIANT", "ssh"), ("GIT_CONFIG_GLOBAL", "/dev/null"), ("GIT_CONFIG_NOSYSTEM", "1")]
            {
                std::env::set_var(k, v);
            }
        }
    });
}
/// A GitHub for one test: a bare repository, and what `gh` was asked.
pub struct Hub(PathBuf);
impl Hub {
    pub fn new(dir: &Dir, issues: Value) -> Hub {
        fake_online();
        let hub = Hub(dir.at("hub"));
        hub.put("issues", &issues.to_string());
        hub.put("base", "main");
        git(&dir.0, &["init", "-q", "--bare", "-b", "main", "hub/bare.git"]).unwrap();
        hub
    }
    pub fn put(&self, f: &str, text: &str) {
        write(&self.0.join(f), text).unwrap();
    }
    pub fn there(&self, args: &str) -> Result<String, String> {
        git(&self.0.join("bare.git"), &args.split(' ').collect::<Vec<_>>())
    }
    pub fn asked(&self, what: &str) -> Vec<Vec<String>> {
        let all = fs::read_to_string(self.0.join("asked")).unwrap_or_default();
        all.split('\u{1e}').map(|c| c.split('\u{1f}').map(String::from).collect::<Vec<_>>()).filter(|a| a.iter().take(2).cloned().collect::<Vec<_>>().join(" ") == what).collect()
    }
}
pub fn cli(home: &Path, args: &[&str]) -> (i32, String) {
    let out = Command::new(EXE).args(args).env("HOME", home).stdin(std::process::Stdio::null()).output().unwrap();
    (out.status.code().unwrap_or(-1), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
}
