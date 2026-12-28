#!/usr/bin/env node
// Every `claude` that the workshop's networks start is this program: it sets the money aside (src/purse.mjs), then runs the
// real thing with the lower cap and the model of caps.json, and notes what it cost. The factory's own caps are higher, and
// the reviewer has none. `node capped.mjs <config.json> <claude's arguments>`, where the config is { home, claude, limit, total }.
import { spawn } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { settle, take } from '../src/purse.mjs';

const [config, ...args] = process.argv.slice(2);
const { home, claude, total } = JSON.parse(readFileSync(config, 'utf8'));
const CAPS = JSON.parse(readFileSync(new URL('caps.json', import.meta.url), 'utf8'));
const opt = (f) => (args.includes(f) ? args[args.indexOf(f) + 1] : undefined);
const set = (f, v) => { if (args.includes(f)) args[args.indexOf(f) + 1] = v; else args.push(f, v); };

/** A refusal in the form of a result, so whoever asked reads it as any other. */
function refuse(why) {
  console.log(JSON.stringify({ type: 'result', subtype: 'error_max_budget_usd', is_error: true, total_cost_usd: 0, result: why }));
  process.exit(1);
}

const job = opt('--system-prompt') !== undefined ? 'review' : /^## Your (?:stage|job): (\w+)/m.exec(opt('-p') ?? '')?.[1];
const cap = CAPS[job];
if (!cap) refuse(`agents/caps.json has no cap for "${job}", so it is not asked`);
// One card is worked on at a time, so the board says whose call this is.
const card = job === 'plan' ? undefined : Object.values(JSON.parse(readFileSync(join(home, 'board.json'), 'utf8')).cards).find((c) => ['Building', 'Review'].includes(c.column));
if (job !== 'plan' && !card) refuse('no card is being worked on');
const mine = take(home, { who: card?.id ?? 'plan', job, cap: cap.usd, limit: card?.limit, total: total ?? undefined });
if (!mine.id) refuse(mine.why);
set('--max-budget-usd', String(mine.cap));
set('--model', cap.model);
// The factory lets its agents write files and not delete them, and does not tell them.
if (['tests', 'build'].includes(job)) set('--append-system-prompt', 'You can create and change files here, but the permissions do not let you delete, move or rename one. So never make a temporary file in this project, not even to try something: any file that is left uncommitted makes your work unusable. If the task needs a file deleted, say so in your answer.');

const child = spawn(claude[0], [...claude.slice(1), ...args], { stdio: ['inherit', 'pipe', 'inherit'] });
for (const s of ['SIGTERM', 'SIGINT', 'SIGHUP']) process.on(s, () => child.kill(s));
let rest = '';
let result;
const read = (line) => { try { const m = JSON.parse(line); if (m.type === 'result') result = m; } catch { /* not a line of JSON */ } };
child.stdout.setEncoding('utf8').on('data', (d) => {
  process.stdout.write(d);
  const lines = (rest + d).split('\n');
  rest = lines.pop();
  lines.forEach(read);
});
child.on('error', (e) => { console.error(e.message); process.exitCode = 1; });
child.on('close', (code) => {
  read(rest);
  // Without a result nobody knows what it cost, so it stays at its cap.
  if (typeof result?.total_cost_usd === 'number') settle(home, mine.id, { total: result.total_cost_usd, session: result.session_id, resumed: opt('--resume') });
  process.exitCode = code ?? 1;
});
