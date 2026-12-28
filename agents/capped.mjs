#!/usr/bin/env node
// Every `claude` that the workshop's networks start is this program: it sets the money aside (src/purse.mjs), then runs the
// agent that has this job (src/models.mjs) with the lower cap of caps.json, and notes what it cost. The factory's own caps are
// higher, and the reviewer has none. `node capped.mjs <config.json> <claude's arguments>`, the config being { home, claude, total, agents }.
import { spawn } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { agent, models } from '../src/models.mjs';
import { session, settle, take } from '../src/purse.mjs';

const [config, ...args] = process.argv.slice(2);
const { home, claude, total, agents } = JSON.parse(readFileSync(config, 'utf8'));
const opt = (f) => (args.includes(f) ? args[args.indexOf(f) + 1] : undefined);
const set = (f, v) => { if (args.includes(f)) args[args.indexOf(f) + 1] = v; else args.push(f, v); };

/** A refusal in the form of a result, so whoever asked reads it as any other. */
function refuse(why, subtype = 'error_max_budget_usd') {
  console.log(JSON.stringify({ type: 'result', subtype, is_error: true, total_cost_usd: 0, result: why }));
  process.exit(1);
}

const job = opt('--system-prompt') !== undefined ? 'review' : /^## Your (?:stage|job): (\w+)/m.exec(opt('-p') ?? '')?.[1];
let mind;
let cap;
try {
  cap = models(home)[job];
  if (!cap) refuse(`agents/caps.json has no cap for "${job}", so it is not asked`);
  mind = agent(cap.who, agents);
} catch (e) { refuse(e.message, 'error_no_such_agent'); }
// One card is worked on at a time, so the board says whose call this is.
const card = job === 'plan' ? undefined : Object.values(JSON.parse(readFileSync(join(home, 'board.json'), 'utf8')).cards).find((c) => ['Building', 'Review'].includes(c.column));
if (job !== 'plan' && !card) refuse('no card is being worked on');
const mine = take(home, { who: card?.id ?? 'plan', job, by: mind.by, cap: cap.usd, limit: card?.limit, total: total ?? undefined, free: mind.free });
if (!mine.id) refuse(mine.why);

// The factory lets its agents write files and not delete them, and does not tell them.
const RULE = 'You can create and change files here, but the permissions do not let you delete, move or rename one. So never make a temporary file in this project, not even to try something: any file that is left uncommitted makes your work unusable. If the task needs a file deleted, say so in your answer.';
const writes = ['tests', 'build'].includes(job);
let resumed = opt('--resume');
const before = resumed ? session(home, resumed) : undefined;

if (mind.command) await other();
else code();

/** Claude Code, on your account or with another service's model behind it. */
function code() {
  set('--max-budget-usd', mind.free ? '100' : String(mine.cap));
  set('--model', mind.model);
  if (writes) set('--append-system-prompt', RULE);
  // Another agent's session means nothing here. The task says all that is needed.
  if (before && before.by !== mind.by) {
    args.splice(args.indexOf('--resume'), 2);
    if (args.includes('--fork-session')) args.splice(args.indexOf('--fork-session'), 1);
    resumed = undefined;
  }
  // Claude Code asks a small model for small things: with another service behind it, that is the same one.
  const env = mind.env ? { ...process.env, ANTHROPIC_DEFAULT_HAIKU_MODEL: mind.model, ...mind.env } : process.env;
  const child = spawn(claude[0], [...claude.slice(1), ...args], { stdio: ['inherit', 'pipe', 'inherit'], env });
  for (const s of ['SIGTERM', 'SIGINT', 'SIGHUP']) process.on(s, () => child.kill(s));
  let rest = '';
  let result;
  const line = (l) => {
    let m;
    try { m = JSON.parse(l); } catch { /* not a line of JSON */ }
    if (m?.type === 'result') result = m;
    // Claude Code puts a price on a model that costs nothing.
    if (l) console.log(m?.type === 'result' && mind.free ? JSON.stringify({ ...m, total_cost_usd: 0 }) : l);
  };
  child.stdout.setEncoding('utf8').on('data', (d) => {
    const lines = (rest + d).split('\n');
    rest = lines.pop();
    lines.forEach(line);
  });
  child.on('error', (e) => { console.error(e.message); process.exitCode = 1; });
  child.on('close', (exit) => {
    line(rest);
    // Without a result nobody knows what it cost, so it stays at its cap.
    if (typeof result?.total_cost_usd === 'number') settle(home, mine.id, { total: mind.free ? 0 : result.total_cost_usd, session: result.session_id, resumed });
    process.exitCode = exit ?? 1;
  });
}

/** Any program: the job as JSON on its standard input, `{ "answer": …, "usd": 0.12 }` on its standard output. */
async function other() {
  let prompt = opt('-p');
  if (job === 'review') { prompt = ''; for await (const d of process.stdin.setEncoding('utf8')) prompt += d; }
  const system = [opt('--system-prompt'), writes && RULE].filter(Boolean).join('\n\n');
  const child = spawn(mind.command[0], mind.command.slice(1), { stdio: ['pipe', 'pipe', 'pipe'], env: { ...process.env, ...mind.env } });
  for (const s of ['SIGTERM', 'SIGINT', 'SIGHUP']) process.on(s, () => child.kill(s));
  let out = '';
  let err = '';
  child.stdout.setEncoding('utf8').on('data', (d) => { out += d; });
  // Whatever it writes there shows that it is alive: the factory stops an agent that is silent for long.
  child.stderr.setEncoding('utf8').on('data', (d) => { err = (err + d).slice(-2000); if (opt('--output-format') === 'stream-json') console.log(JSON.stringify({ type: 'system', subtype: 'working' })); });
  child.stdin.on('error', () => {});
  child.stdin.end(JSON.stringify({ job, model: mind.model, system, prompt, schema: JSON.parse(opt('--json-schema') ?? '{}'), writes, usd: mine.cap }));
  const failed = (why) => { console.log(JSON.stringify({ type: 'result', subtype: 'error_during_execution', is_error: true, total_cost_usd: 0, result: `${mind.by}: ${why}` })); process.exitCode = 1; };
  child.on('error', (e) => failed(e.code === 'ENOENT' ? `${mind.command[0]} is not installed` : e.message));
  child.on('close', (exit) => {
    if (process.exitCode) return;
    let said;
    try { said = JSON.parse(out); } catch { /* said below */ }
    if (exit !== 0 || !said?.answer || typeof said.answer !== 'object') return failed(exit ? `it ended with ${exit}: ${err.trim().slice(-300)}` : 'it did not print {"answer": …}');
    // One that does not say what it cost counts as its cap.
    const usd = mind.free ? 0 : Number.isFinite(said.usd) && said.usd >= 0 ? said.usd : mine.cap;
    // As Claude Code does, a resumed session reports what came before it too.
    const all = (before?.total ?? 0) + usd;
    const id = opt('--session-id') ?? mine.id;
    settle(home, mine.id, { total: all, session: id, resumed });
    console.log(JSON.stringify({ type: 'result', subtype: 'success', is_error: false, session_id: id, total_cost_usd: all, structured_output: said.answer }));
  });
}
