#!/usr/bin/env node
// The workshop on a project of yours, with agents on your account.
//
//   neuron-workshop start <project folder>             the first time: sets up all that is missing, by questions, and opens it
//   neuron-workshop open <project folder> --limit 3    opens it by itself: no terminal has to stay open for it
//   neuron-workshop open <project folder>              look at the board, write cards, merge. No agent that costs money is asked
//   neuron-workshop close <project folder>             --now: even while a card is being worked on
//   neuron-workshop publish <project folder>           shows what would go to GitHub; --yes pushes it and opens the pull request
//   neuron-workshop latest <project folder>            shows what is new on GitHub; --yes tests it and brings it in
//   neuron-workshop list                               the ones that are open
//   neuron-workshop models <project folder> [build=opus review=ollama:qwen3-coder plan=]
//                                                      who does which job; a name changes it, open or not, and none resets it
//
//   --branch <name>   where finished cards go, chosen the first time (default: workshop)
//   --github          take in GitHub issues that you label "workshop", and let you publish. Remembered; --no-github forgets it
//   --page            open the page too (macOS)
//   --stay            run in this terminal until Ctrl-C
//
// Opening it again goes on where it was closed.
import { spawn, spawnSync } from 'node:child_process';
import { closeSync, existsSync, mkdirSync, openSync, readFileSync, readdirSync } from 'node:fs';
import { delimiter, join } from 'node:path';
import readline from 'node:readline/promises';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { choose, models } from '../src/models.mjs';
import { PROJECTS, homeOf, openAt, openProject } from '../src/project.mjs';
import { engine } from '../src/siblings.mjs';
import { start } from '../src/start.mjs';

const fail = (why) => { console.error(why); process.exit(2); };
const USAGE = 'usage: neuron-workshop start|open|close|publish|latest|models <project folder>, or neuron-workshop list\n       open takes --limit <dollars>, --branch <name>, --github, --page and --stay';
let given;
try {
  given = parseArgs({ allowPositionals: true, allowNegative: true, options: { github: { type: 'boolean' }, yes: { type: 'boolean' }, limit: { type: 'string' }, branch: { type: 'string' }, page: { type: 'boolean' }, stay: { type: 'boolean' }, now: { type: 'boolean' } } });
} catch (e) { fail(`${e.message}\n${USAGE}`); }
const { values } = given;
let [what, folder, ...more] = given.positionals;
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

async function stay(dollars) {
  const claude = (process.env.PATH ?? '').split(delimiter).map((d) => join(d, 'claude')).find((f) => existsSync(f));
  const { w, page, again } = await openProject({ folder, claude: [claude ?? 'claude'], dollars, branch: values.branch, github: values.github });
  const before = w.spent();
  console.log(`\nThe workshop on ${w.repo}: ${page.url}\n
${again ? 'It goes on where it was closed.' : 'This is its first time here.'} Finished cards go into the branch "${w.branch}".${w.github ? ` Issues of ${w.github.state.slug} that you label "${w.github.state.label}" come in as cards.` : ''}
${dollars ? `Agents may spend $${dollars.toFixed(2)} until you close it` : 'No agent that costs money is asked: add --limit <dollars> for that'}.${process.stdout.isTTY ? ' Ctrl-C closes it.' : ''}\n`);
  for (const s of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.once(s, () => w.close());
  await w.closed;
  console.log(`Closed. This time it cost $${(w.spent() - before).toFixed(2)}, and $${w.spent().toFixed(2)} in all, as the agents count it.`);
}

/** Shows what would go to GitHub, or come from there, and does it with --yes. */
async function trade(which) {
  const { home, repo } = homeOf(folder);
  const o = openAt(home);
  if (!o) fail(`No workshop is open on ${repo}. Open it with --github first.`);
  const u = new URL(o.url);
  const out = which === 'publish';
  const p = await (await fetch(`${u.origin}/${which}${u.search}`)).json();
  if (p.why) fail(p.why);
  if (!p.commits.length && !p.merges) return console.log(`${out ? p.slug : `"${p.branch}"`} has all of it already.`);
  const where = out ? `${p.slug} (${p.visibility}), branch "${p.branch}", ${p.pr ? `for ${p.pr}` : `for a new pull request into "${p.base}"`}` : `From "${p.base}" of ${p.slug} into "${p.branch}"`;
  console.log(`${where}:\n${p.commits.map((c) => `  ${c}`).join('\n') || '  only merges of what you have'}\n${p.size}${p.rules ? '\nIt changes factory.json, which says what agents may run on this computer: read that first.' : ''}`);
  if (!values.yes) return console.log(out ? 'Nothing was pushed. To publish it, add --yes.' : 'Nothing was changed. To bring it in, add --yes.');
  const r = await (await fetch(`${u.origin}/do${u.search}`, { method: 'POST', body: JSON.stringify({ do: which, commit: p.commit }) })).json();
  if (!r.ok) fail(r.why);
  console.log(out ? `Published: ${r.url}` : `The tests pass, and "${p.branch}" has it now.`);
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
    const child = spawn(process.execPath, [fileURLToPath(import.meta.url), 'open', repo, '--stay', ...(values.limit ? ['--limit', values.limit] : []), ...(values.branch ? ['--branch', values.branch] : []), ...(values.github === undefined ? [] : [values.github ? '--github' : '--no-github'])], { detached: true, stdio: ['ignore', fd, fd], cwd: home });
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
  /** From nothing to an open workshop, by questions. */
  async start() {
    if (!process.stdin.isTTY) fail('start asks questions: run it in a terminal');
    engine(); // says so now if it is not installed
    let known;
    try { known = openAt(homeOf(folder).home); } catch { /* not a project yet */ }
    if (known) fail(`It is open already: ${known.url}\nClose it first to change how it is set up.`);
    const ask = async (question, or = '') => {
      const r = readline.createInterface({ input: process.stdin, output: process.stdout });
      r.on('close', () => { if (!answered) { console.log('\nStopped. Start again to go on.'); process.exit(1); } });
      let answered = false;
      const said = (await r.question(`\n${question}${or ? ` [${or}]` : ''} `)).trim();
      answered = true;
      r.close();
      return said || or;
    };
    const o = await start({ folder, ask, say: (l) => console.log(`\n${l}`), hand: (bin, ...args) => spawnSync(bin, args, { stdio: 'inherit' }).status === 0 });
    if (!o) process.exit(1);
    if (o.dollars && !(process.env.PATH ?? '').split(delimiter).some((d) => existsSync(join(d, 'claude')))) console.log('\nClaude Code is not installed, and it is what builds unless you choose another: https://claude.com/claude-code');
    folder = o.repo;
    Object.assign(values, { limit: o.dollars ? String(o.dollars) : undefined, github: o.github, page: true });
    console.log('');
    await DO.open();
  },
  publish: () => trade('publish'),
  latest: () => trade('latest'),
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
