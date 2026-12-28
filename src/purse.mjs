// What was spent, and on what. Each call of an agent is a file: written with its cap before the call starts, and settled with
// its cost when it is over. So a call that is still running, or that died without saying what it cost, counts as its whole cap.
import { randomUUID } from 'node:crypto';
import { mkdirSync, readFileSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

/** Less than this buys no useful answer, in dollars. */
export const LEAST = 0.05;

const put = (file, value) => { writeFileSync(`${file}.new`, JSON.stringify(value)); renameSync(`${file}.new`, file); };
function calls(home) {
  let names = [];
  try { names = readdirSync(join(home, 'spent')); } catch { /* nothing was spent yet */ }
  return names.filter((n) => n.endsWith('.json')).map((n) => JSON.parse(readFileSync(join(home, 'spent', n), 'utf8')));
}
const sum = (list) => list.reduce((s, c) => s + (c.usd ?? c.cap), 0);

/** Dollars spent on a card (or on 'plan'); on everything, without a name. */
export const spent = (home, who) => sum(calls(home).filter((c) => who === undefined || c.who === who));

/** What is known of an agent's session: who ran it, and what it had cost. */
export const session = (home, id) => calls(home).find((c) => c.session === id);

/** Reviewers are asked at the same time, so one at a time looks at what is left. */
function alone(home, f) {
  const lock = join(home, 'spent', 'lock');
  mkdirSync(join(home, 'spent'), { recursive: true });
  for (;;) {
    try { mkdirSync(lock); break; } catch (e) {
      if (e.code !== 'EEXIST') throw e;
      try { if (Date.now() - statSync(lock).mtimeMs > 5000) rmSync(lock, { recursive: true, force: true }); } catch { /* it was let go */ }
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 10);
    }
  }
  try { return f(); } finally { rmSync(lock, { recursive: true, force: true }); }
}

/**
 * Sets money aside for one call: the least of its own cap, what the card has left and what the whole workshop has left.
 * @param {string} home
 * @param {{who: string, job: string, by?: string, cap: number, limit?: number, total?: number, free?: boolean}} o  `free`: it costs nothing, so no limit stops it
 * @returns {{id?: string, cap: number, why?: string}}  no `id` when there is too little left
 */
export function take(home, { who, job, by = 'claude', cap, limit = Infinity, total = Infinity, free }) {
  return alone(home, () => {
    const id = `${Date.now()}-${randomUUID()}`;
    if (free) { put(join(home, 'spent', `${id}.json`), { who, job, by, cap: 0 }); return { id, cap: 0 }; }
    const left = limit - spent(home, who);
    const all = total - spent(home);
    const mine = Math.floor(Math.min(cap, left, all) * 100 + 1e-6) / 100;
    if (mine < LEAST) return { cap: mine, why: all < left ? `the workshop has reached its limit of $${total.toFixed(2)}` : `${who} has reached its limit of $${limit.toFixed(2)}` };
    put(join(home, 'spent', `${id}.json`), { who, job, by, cap: mine });
    return { id, cap: mine };
  });
}

/** @param {number} total what Claude Code says the session has cost; one that was resumed may count what came before it */
export function settle(home, id, { total, session: name, resumed }) {
  const file = join(home, 'spent', `${id}.json`);
  const before = resumed ? session(home, resumed)?.total ?? 0 : 0;
  put(file, { ...JSON.parse(readFileSync(file, 'utf8')), usd: total >= before ? total - before : total, total, session: name });
}
