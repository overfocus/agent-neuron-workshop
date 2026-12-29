// The project on GitHub, for a workshop that was opened with --github: issues come in as cards, and the project branch goes
// out as a pull request. It uses `git` and `gh`, signed in as you, and never sees a token.
//
//   - Which issues count is the factory's rule (its lib/watch.mjs): you set the label yourself, and nobody changed the text
//     since. On a public repository anyone can write an issue, and its text goes to an agent that runs commands.
//   - What is new on GitHub's default branch comes into the project branch on a person's press too, once the tests pass on
//     the two together. It may be another person's work, and say what agents may run.
//   - Nothing goes out without a person's press, and only the commit that person was shown. Never the default branch, never
//     by force, and the pull request is not merged from here.
import { execFile } from 'node:child_process';
import { join } from 'node:path';
import { mergeTested } from './merge.mjs';
import { labelled } from './siblings.mjs';

const EVERY = 60_000;
export const LABEL = 'workshop';

/** An address may hold a token. */
const clean = (s) => String(s).replace(/\/\/[^@/\s]+@/g, '//').trim();
const call = (cwd, bin, ...args) => new Promise((done, fail) => {
  execFile(bin, args, { cwd, encoding: 'utf8', timeout: 120_000, maxBuffer: 1 << 26, env: { ...process.env, GIT_TERMINAL_PROMPT: '0', GH_PROMPT_DISABLED: '1' } }, (e, out, err) => {
    if (!e) return done(out.trim());
    fail(new Error(e.code === 'ENOENT' ? `${bin} is not installed` : `${bin} ${args[0]}: ${clean(err || e.message).slice(0, 600)}`));
  });
});

/** What GitHub would act on in a text that is only a title: a name it notifies, an issue it links or closes. */
const inert = (s) => s.replace(/[@#]/g, '$&\u200b');

export const slugOf = (url) => /(?:^|[/@.])github\.com[:/]([\w.-]+\/[\w.-]+?)(?:\.git)?\/?$/.exec(url)?.[1];

/** The boxes of an issue are what has to be true when it is done. */
export function cardOf({ key, ask, title }) {
  const issue = Number(key.split('#').at(-1));
  const [first, ...rest] = ask.split('\n');
  const text = rest.join('\n').trim();
  const checks = [...text.matchAll(/^\s*[-*] \[[ xX]\] (.+)$/gm)].map((m) => m[1].trim());
  return { title: first.trim() || title, text, checks, issue };
}

/**
 * @param {object} o
 * @param {string} o.repo @param {string} o.branch  the project branch
 * @param {string} o.home  our folder, for the merge
 * @param {() => object[]} o.cards  the board's cards
 * @param {(card: object) => void} o.add  puts an issue's card on the board, which knows the ones it has
 * @param {number} [o.every]
 */
export async function connect({ repo, home, branch, cards, add, every = EVERY }) {
  const git = (...a) => call(repo, 'git', ...a);
  // Whoever is signed in with `gh` can push, also when git was never told.
  const online = (...a) => git('-c', 'credential.https://github.com.helper=!gh auth git-credential', ...a);
  const gh = (...a) => call(repo, 'gh', ...a);
  const url = await git('remote', 'get-url', 'origin').catch(() => '');
  const slug = slugOf(url);
  if (!slug) throw new Error(`--github needs a remote "origin" on github.com${url ? `, and it is ${clean(url)}` : ''}`);
  // What is shown has to be where it goes.
  const out = await git('remote', 'get-url', '--push', 'origin');
  if (slugOf(out)?.toLowerCase() !== slug.toLowerCase()) throw new Error(`"origin" is read from ${slug} and pushed to ${clean(out)}: they have to be the same`);
  const about = JSON.parse(await gh('repo', 'view', slug, '--json', 'defaultBranchRef,visibility'));
  const base = about.defaultBranchRef?.name;
  if (!base) throw new Error(`${slug} is empty on GitHub: push your first commit there yourself`);
  if (base === branch) throw new Error(`"${branch}" is the default branch of ${slug}, and the workshop does not push that`);

  const state = { slug, base, label: LABEL, visibility: about.visibility.toLowerCase(), notes: [], pr: undefined, behind: 0, busy: false };
  let ended = false;
  let looking = false;
  const theirs = `refs/remotes/origin/${base}`;
  const get = () => online('fetch', '-q', 'origin', `+refs/heads/${base}:${theirs}`);
  const count = async () => { state.behind = Number(await git('rev-list', '--count', `refs/heads/${branch}..${theirs}`)); };
  async function look() {
    if (looking || ended) return;
    looking = true;
    try {
      const issues = (await labelled({ path: repo, slug }, LABEL)).filter((i) => !i.pr);
      if (ended) return;
      const known = new Set(cards().map((c) => c.issue));
      const fresh = issues.map((i) => ({ ...i, card: cardOf(i) })).filter((i) => !known.has(i.card.issue));
      for (const i of fresh) if (!i.not) add(i.card);
      state.notes = fresh.filter((i) => i.not).map((i) => `Issue #${i.card.issue} ${i.not}, so it was left out. Read it, then take the label "${LABEL}" off and put it back.`);
      if (!going) { await get(); await count(); }
    } catch (e) {
      state.notes = [`GitHub could not be read, and is tried again: ${clean(e.message)}`];
    } finally { looking = false; }
  }
  let going = false;
  await look();
  const timer = setInterval(look, every);

  const pull = async () => JSON.parse(await gh('pr', 'list', '-R', slug, '--head', branch, '--base', base, '--state', 'open', '--json', 'number,url,isCrossRepository')).find((p) => !p.isCrossRepository);

  /** What would go out now: the commit, and all that GitHub's default branch does not have. */
  async function preview() {
    await get();
    const commit = await git('rev-parse', `refs/heads/${branch}`);
    const range = `refs/remotes/origin/${base}..${commit}`;
    const inside = new Set((await git('rev-list', range)).split('\n').filter(Boolean));
    return {
      slug, base, branch, visibility: state.visibility, commit,
      // The first parents: a line for each merged card, and one for each commit of yours that was never pushed.
      commits: (await git('log', '--first-parent', '--format=%h %s', range)).split('\n').filter(Boolean),
      size: inside.size ? await git('diff', '--shortstat', `refs/remotes/origin/${base}...${commit}`) : '',
      cards: cards().filter((c) => inside.has(c.commit)).map(({ id, title, issue }) => ({ id, title, issue })),
      pr: (await pull())?.url,
    };
  }

  /** Pushes the commit that was shown, and opens the pull request or brings it up to date. */
  async function publish(shown) {
    if (going) throw new Error('something else is going to or coming from GitHub: wait for it');
    going = true;
    try {
      const p = await preview();
      if (!shown || p.commit !== shown) throw new Error(`"${branch}" is not what you were shown any more. Look again`);
      if (!p.commits.length) throw new Error(`${slug} has all of it already`);
      const title = p.cards.length === 1 ? inert(p.cards[0].title) : p.cards.length ? `${p.cards.length} cards from the workshop` : 'Changes from the workshop';
      const body = [
        ...p.cards.map((c) => `- ${inert(c.title)}${c.issue ? ` (closes #${c.issue})` : ''}`), '',
        'Each card had its tests written first, was built and reviewed by agents, and was merged into this branch by a person.',
        'Merge this with a merge commit. After a squash or a rebase, the next pull request would show these changes again.',
      ].join('\n').trim();
      await online('push', '-q', 'origin', `${p.commit}:refs/heads/${branch}`);
      const there = await pull();
      if (there) await gh('pr', 'edit', String(there.number), '-R', slug, '--title', title, '--body', body);
      state.pr = there?.url ?? (await gh('pr', 'create', '-R', slug, '--head', branch, '--base', base, '--title', title, '--body', body)).split('\n').at(-1);
      return state.pr;
    } finally { going = false; }
  }

  /** What would come in now: what the default branch on GitHub has and the project branch does not. */
  async function news() {
    await get();
    const commit = await git('rev-parse', theirs);
    const range = `refs/heads/${branch}..${commit}`;
    const files = (await git('diff', '--name-only', `refs/heads/${branch}...${commit}`)).split('\n');
    return {
      slug, base, branch, commit,
      commits: (await git('log', '--no-merges', '--format=%h %an: %s', range)).split('\n').filter(Boolean),
      merges: Number(await git('rev-list', '--count', '--merges', range)),
      size: await git('diff', '--shortstat', `refs/heads/${branch}...${commit}`),
      // Who may change this file changes what agents run on your computer.
      rules: files.includes('factory.json'),
    };
  }
  /** Merges the commit that was shown into the project branch, if the tests pass on what comes out. */
  async function latest(shown) {
    if (going) throw new Error('something else is going to or coming from GitHub: wait for it');
    going = true;
    state.busy = true;
    try {
      const { commit, commits, merges } = await news();
      if (!shown || commit !== shown) throw new Error(`"${base}" on GitHub is not what you were shown any more. Look again`);
      if (!commits.length && !merges) throw new Error(`"${branch}" has all of it already`);
      if (cards().some((c) => c.column === 'Landing')) throw new Error('a card is being merged: wait for it');
      const tip = await git('rev-parse', `refs/heads/${branch}`);
      const r = await mergeTested({ repo, branch, dir: join(home, 'work', 'latest'), tip, commit, message: `Bring in the latest of ${base}`, ff: true, note: 'latest', still: () => !ended });
      if (r.why) throw new Error(r.why);
      await count();
      return r.commit;
    } finally { going = false; state.busy = false; }
  }

  return { state, look, preview, publish, news, latest, close() { ended = true; clearInterval(timer); } };
}
