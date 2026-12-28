#!/usr/bin/env node
// The workshop on a project of yours, with agents on your account.
//
//   neuron-workshop open <project folder> --limit 3    opens it by itself: no terminal has to stay open for it
//   neuron-workshop open <project folder>              look at the board, write cards, merge. No agent that costs money is asked
//   neuron-workshop close <project folder>             --now: even while a card is being worked on
//   neuron-workshop list                               the ones that are open
//   neuron-workshop models <project folder> [build=opus review=ollama:qwen3-coder plan=]
//                                                      who does which job; a name changes it, open or not, and none resets it
//
//   --branch <name>   where finished cards go, chosen the first time (default: workshop)
//   --page            open the page too (macOS)
//   --stay            run in this terminal until Ctrl-C
//
// Opening it again goes on where it was closed.
import { spawn } from 'node:child_process';
import { closeSync, existsSync, mkdirSync, openSync, readFileSync, readdirSync } from 'node:fs';
import { delimiter, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { choose, models } from '../src/models.mjs';
import { PROJECTS, homeOf, openAt, openProject } from '../src/project.mjs';

const fail = (why) => { console.error(why); process.exit(2); };
const USAGE = 'usage: neuron-workshop open|close|models <project folder>, or neuron-workshop list\n       open takes --limit <dollars>, --branch <name>, --page and --stay';
let given;
try {
  given = parseArgs({ allowPositionals: true, options: { limit: { type: 'string' }, branch: { type: 'string' }, page: { type: 'boolean' }, stay: { type: 'boolean' }, now: { type: 'boolean' } } });
} catch (e) { fail(`${e.message}\n${USAGE}`); }
const { values, positionals: [what, folder, ...more] } = given;
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

async function stay(dollars) {
  const claude = (process.env.PATH ?? '').split(delimiter).map((d) => join(d, 'claude')).find((f) => existsSync(f));
  const { w, page, again } = await openProject({ folder, claude: [claude ?? 'claude'], dollars, branch: values.branch });
  const before = w.spent();
  console.log(`\nThe workshop on ${w.repo}: ${page.url}\n
${again ? 'It goes on where it was closed.' : 'This is its first time here.'} Finished cards go into the branch "${w.branch}".
${dollars ? `Agents may spend $${dollars.toFixed(2)} until you close it` : 'No agent that costs money is asked: add --limit <dollars> for that'}.${process.stdout.isTTY ? ' Ctrl-C closes it.' : ''}\n`);
  for (const s of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.once(s, () => w.close());
  await w.closed;
  console.log(`Closed. This time it cost $${(w.spent() - before).toFixed(2)}, and $${w.spent().toFixed(2)} in all, as the agents count it.`);
}

const DO = {
  async open() {
    const dollars = values.limit === undefined ? 0 : Number(values.limit);
    if (values.limit !== undefined && !(dollars > 0)) fail('--limit is a number of dollars, such as 3');
    if (values.stay) return stay(dollars);
    const { home, repo } = homeOf(folder);
    const other = openAt(home);
    if (other) throw new Error(`it is open already: ${other.url}`);
    mkdirSync(home, { recursive: true, mode: 0o700 });
    const log = join(home, 'open.log'); // it holds the page's address, so only you may read it
    const fd = openSync(log, 'w', 0o600);
    // A process of its own, in a session of its own: closing the terminal, or whatever else started this, does not end it.
    const child = spawn(process.execPath, [fileURLToPath(import.meta.url), 'open', repo, '--stay', ...(values.limit ? ['--limit', values.limit] : []), ...(values.branch ? ['--branch', values.branch] : [])], { detached: true, stdio: ['ignore', fd, fd], cwd: home });
    closeSync(fd);
    let ended = false;
    child.on('exit', () => { ended = true; });
    while (!ended && openAt(home)?.pid !== child.pid) await wait(60);
    if (ended) fail(readFileSync(log, 'utf8').trim());
    child.unref();
    const { url } = openAt(home);
    console.log(`${readFileSync(log, 'utf8').trim() || url}\nIt runs by itself. To close it: neuron-workshop close ${folder}`);
    if (values.page && process.platform === 'darwin') spawn('open', [url], { stdio: 'ignore' });
  },
  async close() {
    const { home, repo } = homeOf(folder);
    const o = openAt(home);
    if (!o) return console.log(`No workshop is open on ${repo}.`);
    const u = new URL(o.url);
    const r = await (await fetch(`${u.origin}/do${u.search}`, { method: 'POST', body: JSON.stringify({ do: 'close', now: values.now }) })).json();
    if (!r.ok) fail(`${r.why}. Close it anyway with --now.`);
    for (let i = 0; i < 250 && openAt(home); i++) await wait(60);
    if (openAt(home)) fail('it has not closed yet');
    console.log(`Closed. \`open\` goes on where it was.`);
  },
  models() {
    const { home, repo } = homeOf(folder);
    mkdirSync(home, { recursive: true, mode: 0o700 });
    for (const m of more) {
      const at = m.indexOf('=');
      if (at < 1) fail('a choice looks like build=opus');
      choose(home, m.slice(0, at), m.slice(at + 1));
    }
    console.log(`Who does what on ${repo}:`);
    for (const [job, { who, usd }] of Object.entries(models(home))) console.log(`  ${job.padEnd(8)}${who.padEnd(28)}at most $${usd.toFixed(2)} a call`);
  },
  list() {
    const open = existsSync(PROJECTS) ? readdirSync(PROJECTS).map((d) => openAt(join(PROJECTS, d))).filter(Boolean) : [];
    console.log(open.length ? open.map((o) => `${o.repo}\n  ${o.url}`).join('\n') : 'No workshop is open.');
  },
};

if (!Object.hasOwn(DO, what ?? '') || (what === 'list') === Boolean(folder) || (more.length && what !== 'models')) fail(USAGE);
try { await DO[what](); } catch (e) { fail(e.message); }
