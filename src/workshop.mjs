// A workshop that is open: one live run of the network on one project, and what a page or a test can do with it.
import { spawn } from 'node:child_process';
import { chmodSync, closeSync, mkdirSync, openSync, readFileSync, readSync, rmSync, writeFileSync } from 'node:fs';
import { delimiter, dirname, join, resolve } from 'node:path';
import readline from 'node:readline';
import { fileURLToPath } from 'node:url';
import { due, underWay } from './board.mjs';
import { answer, seat, state as desk } from './desk.mjs';
import { BUILD_NETWORK, REVIEW_NETWORK, engine, git, project } from './siblings.mjs';
import { AGENTS, choose as give, models, offers } from './models.mjs';
import { spent } from './purse.mjs';
import { createWatch } from './watch.mjs';

const HERE = dirname(fileURLToPath(import.meta.url));
const NEURONS = join(HERE, 'neurons.mjs');

/** The two network files of a run. The review is the reviewer's own file with other ends: `pr` and `report` are ours. */
export function networks(home) {
  const review = JSON.parse(readFileSync(REVIEW_NETWORK, 'utf8'));
  const from = dirname(REVIEW_NETWORK);
  const ours = (id, description) => ({ id, description, serve: ['node', NEURONS, id], env: ['WORKSHOP', 'HOME', 'TMPDIR'], ...(review.budget && { cost: Object.fromEntries(Object.keys(review.budget).map((u) => [u, 0])) }) });
  const ends = { pr: ours('pr', 'The commit to review.'), report: ours('report', 'What was found, for the board.') };
  for (const id of Object.keys(ends)) if (!review.neurons.some((n) => n.id === id)) throw new Error(`the reviewer has no neuron "${id}" any more`);
  review.neurons = review.neurons.map((n) => ends[n.id] ?? { ...n, ...(n.serve && { serve: n.serve.map((a) => (a.endsWith('.mjs') ? join(from, a) : a)) }) });
  writeFileSync(join(home, 'review.network.json'), JSON.stringify({ ...review, name: 'review', entry: 'pr', exit: 'report' }, null, 1));

  const file = join(home, 'workshop.network.json');
  const own = readFileSync(join(HERE, '../network/workshop.network.json'), 'utf8').replaceAll('"../src/neurons.mjs"', JSON.stringify(NEURONS)).replace('"BUILD_NETWORK"', JSON.stringify(BUILD_NETWORK));
  const net = JSON.parse(own);
  // What the build may do has to be said out here too. It is read from the build's own file, so the two cannot disagree.
  const inside = JSON.parse(readFileSync(BUILD_NETWORK, 'utf8')).neurons.map((n) => n.may ?? {});
  const all = (what) => [...new Set(inside.flatMap((m) => m[what] ?? []))];
  net.neurons.find((n) => n.id === 'build').may = { connect: all('connect'), read: all('read'), write: all('write') };
  writeFileSync(file, JSON.stringify(net, null, 1));
  return file;
}

/** Reads a file of JSON lines as it grows: each call gives the new ones. */
function tail(file) {
  const buf = Buffer.alloc(1 << 20);
  let at = 0;
  let rest = Buffer.alloc(0);
  return () => {
    let fd;
    try { fd = openSync(file, 'r'); } catch { return []; }
    const chunks = [rest];
    for (let n; (n = readSync(fd, buf, 0, buf.length, at)) > 0; at += n) chunks.push(Buffer.from(buf.subarray(0, n)));
    closeSync(fd);
    const all = Buffer.concat(chunks);
    const end = all.lastIndexOf(10) + 1;
    rest = all.subarray(end);
    return all.subarray(0, end).toString('utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l));
  };
}

/**
 * @param {object} o
 * @param {string} o.repo      a checkout of the project
 * @param {string} o.home      a folder of ours: the board, the cards' folders, the run
 * @param {string} [o.branch]  the project branch, made from what is checked out if there is none
 * @param {string[]} o.claude  the command that is asked. It has no default, so that nobody pays for Claude by accident.
 * @param {number} [o.tries] @param {number} [o.limit]  see board.mjs
 * @param {number} [o.total]   dollars for everything together, planning included; without it only the cards have a limit
 * @param {string} [o.agents]  the file with agents of yours, see models.mjs
 */
export async function openWorkshop({ repo, home, branch = 'workshop', claude, tries = 3, limit = 3, total, agents: theirs = AGENTS }) {
  if (!claude?.length) throw new Error('say which `claude` to run: the scripted one, or the real one, which costs money');
  if (['main', 'master'].includes(branch)) throw new Error(`the project branch cannot be ${branch}`);
  repo = git(repo, 'rev-parse', '--show-toplevel');
  mkdirSync(join(home, 'work'), { recursive: true });
  home = resolve(home);
  try { git(repo, 'rev-parse', '--verify', '-q', `refs/heads/${branch}`); } catch { git(repo, 'branch', branch); }
  // Cards start from this branch, so what counts is how it says the project is tested.
  try { project(repo, `refs/heads/${branch}`); } catch (e) { throw new Error(`on the branch "${branch}", ${e.message}`); }

  // The only `claude` on the networks' PATH is ours, which keeps to the limits and then runs the one that was asked for.
  const agents = join(home, 'agents');
  mkdirSync(agents, { recursive: true });
  writeFileSync(join(agents, 'config.json'), JSON.stringify({ home, claude, total, agents: theirs }));
  const quote = (s) => `'${s.replaceAll("'", `'\\''`)}'`;
  writeFileSync(join(agents, 'claude'), `#!/bin/sh\nexec ${[process.execPath, join(HERE, '../agents/capped.mjs'), join(agents, 'config.json')].map(quote).join(' ')} "$@"\n`);
  chmodSync(join(agents, 'claude'), 0o755);

  const stream = join(home, 'stream.jsonl');
  const inside = join(home, 'inside.jsonl');
  for (const f of [stream, inside]) rmSync(f, { force: true });
  const plan = { model: 'sonnet', effort: 'medium', maxBudgetUsd: 1, stallMs: 300_000 };
  const child = spawn(engine(), ['run', networks(home), '--inputs', '-', '--stream', stream, '--inspect', 'build', '--inspect', 'review', '--inspect-stream', inside], {
    cwd: home,
    env: { ...process.env, PATH: `${agents}${delimiter}${process.env.PATH}`, FACTORY_AGENT: 'claude', FACTORY_OPEN_PR: '', PR_ASK: '', WORKSHOP: JSON.stringify({ repo, home, branch, tries, limit, plan }) },
    stdio: ['pipe', 'ignore', 'pipe'],
  });
  child.stdin.on('error', () => {}); // it ended first: `closed` says so
  const send = (source, payload) => child.stdin.writable && child.stdin.write(`${JSON.stringify({ source, payload })}\n`);

  let log = '';
  let over = false;
  let timer;
  const closed = new Promise((done) => child.on('close', () => { over = true; clearInterval(timer); done(); }));
  const you = await new Promise((done, fail) => {
    readline.createInterface({ input: child.stderr }).on('line', (l) => {
      if (l.startsWith('desk: ')) done(seat(l.slice(6).trim()));
      else log = `${log}${l}\n`.slice(-4000);
    });
    closed.then(() => fail(new Error(`the engine ended: ${log.trim()}`)));
  });

  const state = () => { try { return JSON.parse(readFileSync(join(home, 'board.json'), 'utf8')); } catch { return { next: 1, cards: {}, ideas: {} }; } };
  const lost = ({ id, turn }, code, neuron, message) => send('watch', { lost: { id, turn }, code, neuron, message });
  const events = [];
  const seen = createWatch({ state, lost });

  // What was under way when the workshop was closed.
  for (const it of underWay(state())) lost(it, 'closed', 'workshop');

  let nudged = 0;
  const outer = tail(stream);
  const inner = tail(inside);
  timer = setInterval(() => {
    const now = outer(); // read first: what failed inside was written before what it made fail out here
    for (const e of inner()) seen.inside(e);
    for (const e of now) {
      events.push(e);
      if (events.length > 5000) events.shift();
      seen(e);
    }
    // The engine starts nothing by itself. So when there is room and a card is ready, the board is told to take it.
    if (due(state()) && Date.now() - nudged > 500) { nudged = Date.now(); send('watch', { next: true }); }
  }, 100);

  return {
    repo, home, branch, total, state,
    spent: (id) => spent(home, id),
    events, closed,
    get over() { return over; },
    log: () => log,
    models: () => models(home),
    offers: () => offers(theirs),
    /** Another model for a job, from its next call on. */
    give: (job, who) => give(home, job, who, theirs),
    idea: (text) => send('ideas', { idea: text }),
    add: (card) => send('moves', { add: card }),
    edit: (card) => send('moves', { edit: card }),
    move: (id, what, more = {}) => send('moves', { ...more, move: id, do: what }),
    /** Press a button of a question. The answer goes through the engine's desk, as any person's does. */
    async choose(id, option) {
      const it = { ...state().cards, ...state().ideas }[id];
      const item = (await desk(you))?.items?.find((i) => i.status === 'waiting' && i.payload?.card?.id === id && i.payload.card.turn === it?.turn);
      if (!item) return { ok: false, why: 'nobody is asking about this any more' };
      const r = await answer(you, { item: item.id, kind: 'choose', option });
      return r.status === 200 ? { ok: true } : { ok: false, why: r.json?.error ?? 'refused' };
    },
    /** What a card changes: against the project branch, or, once merged, in its merge. */
    diff(id) {
      const c = state().cards[id];
      if (c?.commit) return git(repo, 'diff', `${c.commit}^1`, c.commit);
      return c?.task?.commit ? git(repo, 'diff', `${branch}...${c.task.commit}`) : '';
    },
    async close() { child.kill('SIGTERM'); await closed; },
  };
}
