#!/usr/bin/env node
// One neuron of the workshop: `node neurons.mjs <name>`. WORKSHOP is a JSON object: { repo, branch, home, tries, limit, plan }.
import { existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import readline from 'node:readline';
import { createBoard } from './board.mjs';
import { spent } from './purse.mjs';
import { change, claude, git, install, lock, problemWith, run, serve } from './siblings.mjs';

const W = JSON.parse(process.env.WORKSHOP);
const object = (properties) => ({ type: 'object', properties, required: Object.keys(properties), additionalProperties: false });
const text = { type: 'string' };
const texts = { type: 'array', items: text };
const PLAN = object({ question: text, options: texts, cards: { type: 'array', items: object({ title: text, text, checks: texts }) } });
const save = (file, value) => { writeFileSync(`${file}.new`, JSON.stringify(value, null, 1)); renameSync(`${file}.new`, file); };
const tried = (f) => { try { return f(); } catch { return ''; } };
const has = (branch) => tried(() => git(W.repo, 'rev-parse', '--verify', '-q', `refs/heads/${branch}`));

/** The board answers one signal at a time and keeps its state in a file, so a workshop can be closed and opened again. */
function board() {
  const file = join(W.home, 'board.json');
  const state = existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : { next: 1, cards: {}, ideas: {} };
  const decide = createBoard({ state, tries: W.tries, limit: W.limit, spent: (id) => spent(W.home, id), now: Date.now });
  const say = (m) => process.stdout.write(`${JSON.stringify(m)}\n`);
  save(file, state);
  readline.createInterface({ input: process.stdin }).on('line', (l) => {
    if (!l.trim()) return;
    const m = JSON.parse(l);
    if (m.type === 'hello') return say({ v: 1, type: 'ready', maxInflight: 100 });
    if (m.type === 'ping') return say({ type: 'pong', n: m.n });
    if (m.type !== 'signal') return;
    let reply;
    try {
      reply = decide(m.payload);
      save(file, state);
    } catch (e) {
      return say({ type: 'error', re: m.re, message: String(e?.message ?? e) });
    }
    say(reply ? { type: 'answer', re: m.re, ...reply } : { type: 'quiet', re: m.re });
  }).on('close', () => process.exit(0));
}

const TEST_FILE = /(^|\/)(tests?|__tests__|specs?|e2e)\/|[._-](test|spec)\.[^/]+$/i;

/**
 * Tests that were committed and could not be locked: files left lying about are moved out of the project, and then the
 * factory's own rules decide. With `tests` in the task, the factory goes straight to the code.
 */
async function keep({ keep: _, ...task }) {
  const { id, worktree } = task;
  const left = git(worktree, 'ls-files', '--others', '--exclude-standard', '-z').split('\0').filter(Boolean);
  let n = 1;
  while (existsSync(join(W.home, 'left', `${id}-${n}`))) n++;
  for (const file of left) {
    const to = join(W.home, 'left', `${id}-${n}`, file);
    mkdirSync(dirname(to), { recursive: true });
    renameSync(join(worktree, file), to);
  }
  const before = git(worktree, 'merge-base', 'HEAD', `refs/heads/${W.branch}`);
  const files = git(worktree, 'diff', '--name-only', '--no-renames', '-z', before, 'HEAD').split('\0').filter(Boolean);
  // Nobody says any more which files are tests, so only what is plainly one is locked.
  const other = files.filter((f) => !TEST_FILE.test(f));
  if (other.length) throw new Error(`its tests cannot be kept, because it also changed ${other.join(', ')}`);
  const said = { files, command: ['npm', 'test'] };
  const problem = await problemWith(worktree, before, said);
  if (problem) throw new Error(`its tests cannot be kept: ${problem}`);
  return { ...task, tests: lock(worktree, before, said), leftovers: [], log: [...task.log.filter((l) => !l.startsWith('stopped: ')), `tests: kept from a try that stopped: ${files.join(', ')}`] };
}

const NEURONS = {
  async plan({ card, idea, answers }) {
    const prompt = `## Your job: plan

Turn the idea below into cards for a board. Another agent builds one card at a time, in this order, and sees only its own card. The current directory is the project. Read what you need of it, and change nothing.

- A card is one small change that works by itself once it is merged. Make as few as the idea needs, and at most eight.
- \`text\` says what to change and what to leave alone. \`checks\` are what a program or a reader can check when it is done.
- If the answer to one question would change the cards, ask it: put it in \`question\`, with two to four short \`options\`, and leave \`cards\` empty. Do not ask what the project or the answers already say. Otherwise leave \`question\` and \`options\` empty.

The idea, and what the person answered so far:

${JSON.stringify({ idea, answers }, null, 2)}
`;
    // On the project branch, not on whatever you have checked out.
    const dir = join(W.home, 'work', 'plan');
    if (existsSync(dir)) git(dir, 'checkout', '-q', '--detach', W.branch);
    else git(W.repo, 'worktree', 'add', '-q', '--detach', dir, W.branch);
    const j = await claude('plan', { prompt, schema: PLAN, tools: 'read', settings: W.plan, cwd: dir });
    return { payload: { card, question: j.question, options: j.options, cards: j.cards } };
  },

  /** The card's folder, on the branch name the factory uses for it. Work of an earlier try is moved aside, never deleted. */
  async bench(task) {
    if (task.worktree && existsSync(task.worktree)) return { payload: task.keep ? await keep(task) : task };
    const branch = `feat/factory-${task.id}`;
    const dir = join(W.home, 'work', task.id);
    if (has(branch) || existsSync(dir)) {
      let n = 1;
      while (has(`${branch}-try${n}`) || existsSync(`${dir}-try${n}`)) n++;
      if (existsSync(dir)) git(W.repo, 'worktree', 'move', dir, `${dir}-try${n}`);
      if (has(branch)) git(W.repo, 'branch', '-m', branch, `${branch}-try${n}`);
    }
    git(W.repo, 'worktree', 'add', '-q', '-b', branch, dir, W.branch);
    const unready = await install(dir);
    if (unready) throw new Error(`the dependencies could not be installed: ${unready}`);
    const base = git(dir, 'rev-parse', 'HEAD');
    return { payload: { ...task, repo: W.repo, branch, worktree: dir, log: [...task.log, `This branch starts at ${base}, so the change is \`git diff ${base}...HEAD\`, not a diff with main.`] } };
  },

  /** The reviewer's first neuron, in place of its `pr`: the change, as its lib/change.mjs reads it. */
  async pr({ card, branch, commit }) {
    const dir = join(W.home, 'reviews', `${card.id}-${card.turn}`);
    rmSync(dir, { recursive: true, force: true });
    mkdirSync(dir, { recursive: true });
    save(join(dir, `${commit}.json`), { ...change(W.repo, branch, dir, W.branch).read(commit), card });
    return { payload: { dir, head: commit } };
  },

  /** And its last, in place of its `report`: what was found goes back to the board. */
  async report({ dir, head, findings, touched, unchecked, skipped, verdict, usd }) {
    const { card, rest } = JSON.parse(readFileSync(join(dir, `${head}.json`), 'utf8'));
    rmSync(dir, { recursive: true, force: true });
    return { payload: { card, review: { verdict, findings, touched, unchecked, skipped, rest, usd } } };
  },

  /** Merges the reviewed commit in a folder of its own, tests what came out, and only then moves the project branch. */
  async land({ card, task, title }) {
    const { commit, branch, worktree, tests } = task;
    const tip = git(W.repo, 'rev-parse', `refs/heads/${W.branch}`);
    const done = (at) => {
      if (existsSync(worktree)) tried(() => git(W.repo, 'worktree', 'remove', worktree)); // not forced: a file nobody committed keeps it
      if (!existsSync(worktree)) tried(() => git(W.repo, 'update-ref', '-d', `refs/heads/${branch}`, commit));
      return { payload: { card, commit: at } };
    };
    const clash = (why) => ({ payload: { card, clash: why } });
    if (git(W.repo, 'merge-base', commit, tip) === commit) return done(tip);
    if (['main', 'master'].includes(W.branch)) return clash(`The workshop does not merge into ${W.branch}.`);
    if (has(branch) !== commit) return clash(`${branch} is no longer the commit you approved.`);
    if (git(W.repo, 'worktree', 'list', '--porcelain').split('\n').includes(`branch refs/heads/${W.branch}`)) return clash(`${W.branch} is checked out somewhere, and moving it would confuse that checkout. Switch that one to another branch, then start again.`);

    const dir = join(W.home, 'work', 'merge');
    const clear = () => tried(() => git(W.repo, 'worktree', 'remove', '--force', dir)); // ours: it holds only this merge
    clear();
    git(W.repo, 'worktree', 'add', '-q', '--detach', dir, tip);
    try {
      const failed = tried(() => git(dir, 'merge', '-q', '--no-ff', '-m', `${title} (${card.id})`, commit) || 'merged') !== 'merged';
      if (failed) return clash(`It no longer fits the project branch: ${git(dir, 'diff', '--name-only', '--diff-filter=U') || 'the merge failed'}.`);
      const unready = await install(dir);
      if (unready) return clash(`The merged code could not be tested: ${unready}`);
      const all = tried(() => JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8')).scripts?.test) && ['npm', 'test'];
      for (const command of [tests?.command, all].filter(Boolean)) {
        const r = await run(dir, command);
        if (!r.ok) return clash(`The tests fail on the merged code: ${r.why}`);
      }
      const merged = git(dir, 'rev-parse', 'HEAD');
      git(W.repo, 'update-ref', '-m', `workshop: ${card.id}`, `refs/heads/${W.branch}`, merged, tip); // refused if somebody moved it meanwhile
      return done(merged);
    } finally {
      clear();
    }
  },
};

const name = process.argv[2];
if (name === 'board') board();
else serve(NEURONS[name]);
