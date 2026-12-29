// The only way the project branch moves: something is merged in a folder of its own, the tests run on what came out, and only
// then the branch goes there. For a finished card, and for what is new on GitHub.
import { git, install, run, testCommand } from './siblings.mjs';

const tried = (f) => { try { return f(); } catch { return ''; } };

/** Answers { commit }, or { why } it was not done, and then nothing has changed. */
export async function mergeTested({ repo, branch, dir, tip, commit, message, ff = false, commands = [], note, still = () => true }) {
  if (['main', 'master'].includes(branch)) return { why: `The workshop does not merge into ${branch}.` };
  if (git(repo, 'worktree', 'list', '--porcelain').split('\n').includes(`branch refs/heads/${branch}`)) return { why: `${branch} is checked out somewhere, and moving it would confuse that checkout. Switch that one to another branch, then start again.` };
  const clear = () => tried(() => git(repo, 'worktree', 'remove', '--force', dir)); // ours: it holds only this merge
  clear();
  git(repo, 'worktree', 'add', '-q', '--detach', dir, tip);
  try {
    let failed;
    try { git(dir, 'merge', '-q', ff ? '--ff' : '--no-ff', '-m', message, commit); } catch (e) { failed = e.message; }
    if (failed) return { why: `It no longer fits the project branch: ${git(dir, 'diff', '--name-only', '--diff-filter=U').split('\n').filter(Boolean).join(', ') || failed}.` };
    const unready = await install(dir);
    if (unready) return { why: `The merged code could not be tested: ${unready}` };
    for (const command of [...commands, testCommand(dir)].filter(Boolean)) {
      const r = await run(dir, command);
      if (!r.ok) return { why: `The tests fail on the merged code: ${r.why}` };
    }
    if (!still()) return { why: 'It was stopped.' };
    const merged = git(dir, 'rev-parse', 'HEAD');
    git(repo, 'update-ref', '-m', `workshop: ${note}`, `refs/heads/${branch}`, merged, tip); // refused if somebody moved it meanwhile
    return { commit: merged };
  } finally {
    clear();
  }
}
