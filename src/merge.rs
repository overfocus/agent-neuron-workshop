//! The only way the project branch moves: something is merged in a folder of its own, the tests run on what came out, and only
//! then the branch goes there. For a finished card, and for what is new on GitHub.
use crate::hold;
use crate::lock::install;
use crate::project::test_command;
use crate::util::{Res, Stop, git};
use std::path::Path;

pub struct Merge<'a> {
    /// Our folder for the project.
    pub home: &'a Path,
    pub repo: &'a Path,
    pub branch: &'a str,
    pub dir: &'a Path,
    pub tip: &'a str,
    pub commit: &'a str,
    pub message: &'a str,
    pub note: &'a str,
    /// Whether the branch may simply move ahead, without a merge commit.
    pub ff: bool,
    /// Tests to run besides the project's own.
    pub command: Option<Vec<String>>,
}

/// Answers with the new commit, or with why it was not done, and then nothing has changed.
pub fn merge_tested(m: &Merge, stop: &Stop) -> Res<Result<String, String>> {
    if ["main", "master"].contains(&m.branch) {
        return Ok(Err(format!("The workshop does not merge into {}.", m.branch)));
    }
    let at = format!("branch refs/heads/{}", m.branch);
    if git(m.repo, &["worktree", "list", "--porcelain"])?.lines().any(|l| l == at) {
        return Ok(Err(format!("{} is checked out somewhere, and moving it would confuse that checkout. Switch that one to another branch, then start again.", m.branch)));
    }
    let dir = m.dir.to_string_lossy();
    let clear = || git(m.repo, &["worktree", "remove", "--force", &dir]); // ours: it holds only this merge
    let _ = clear();
    git(m.repo, &["worktree", "add", "-q", "--detach", &dir, m.tip])?;
    let done = tested(m, stop);
    let _ = clear();
    done
}
fn tested(m: &Merge, stop: &Stop) -> Res<Result<String, String>> {
    if let Err(e) = git(m.dir, &["merge", "-q", if m.ff { "--ff" } else { "--no-ff" }, "-m", m.message, m.commit]) {
        let files = git(m.dir, &["diff", "--name-only", "--diff-filter=U"])?.replace('\n', ", ");
        return Ok(Err(format!("It no longer fits the project branch: {}.", if files.is_empty() { e } else { files })));
    }
    // Before anything of the project runs here: what is tested is what the branch goes to.
    let merged = git(m.dir, &["rev-parse", "HEAD"])?;
    if let Err(why) = install(m.dir, stop) {
        return Ok(Err(format!("The merged code could not be tested: {why}")));
    }
    for command in m.command.clone().into_iter().chain(test_command(m.dir, "HEAD")?) {
        let r = hold::test(m.home, m.dir, &command, stop)?.ran;
        if !r.ok {
            return Ok(Err(format!("The tests fail on the merged code: {}", r.why)));
        }
    }
    if stop.is() {
        return Ok(Err("It was stopped.".into()));
    }
    // Refused if somebody moved it meanwhile.
    git(m.repo, &["update-ref", "-m", &format!("workshop: {}", m.note), &format!("refs/heads/{}", m.branch), &merged, m.tip])?;
    Ok(Ok(merged))
}
