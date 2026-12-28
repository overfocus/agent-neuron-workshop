#!/usr/bin/env node
// A workshop on a made-up project. Nothing of yours is touched, and it is free unless you say --with claude.
//
//   npm run demo                  opens the page: you are the one who decides
//   npm run demo -- --headless    a scripted person decides, and the story is printed
//   npm run demo -- --with claude --limit 3     real agents, on your Claude account: at most $3 in all, planning included
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { delimiter, join } from 'node:path';
import { scripted, until } from '../src/scripted.mjs';
import { servePage } from '../src/server.mjs';
import { git } from '../src/siblings.mjs';
import { openWorkshop } from '../src/workshop.mjs';

const headless = process.argv.includes('--headless');
const after = (f) => (process.argv.includes(f) ? process.argv[process.argv.indexOf(f) + 1] : undefined);
const real = after('--with') === 'claude';
const limit = Number(after('--limit'));
if (real && (headless || !(limit > 0))) {
  console.error('Real agents cost money: say how much with --limit <dollars>, and decide yourself on the page (no --headless).');
  process.exit(2);
}
const claude = real && process.env.PATH.split(delimiter).map((d) => join(d, 'claude')).find((f) => existsSync(f));
if (real && !claude) throw new Error('claude is not installed');
const kept = join(homedir(), '.agent-neuron-workshop'); // a paid run is kept
if (real) mkdirSync(kept, { recursive: true, mode: 0o700 });
const dir = mkdtempSync(join(real ? kept : tmpdir(), 'workshop-'));
const at = scripted(dir, headless ? 0.05 : 1);
const w = await openWorkshop(real ? { ...at, claude: [claude], limit, total: limit } : at);
const page = headless ? null : await servePage(w, { note: real ? 'A made-up project, REAL agents.' : 'A made-up project, scripted agents, pretend costs.' });
let code = 0;
try {
  if (page) {
    console.log(`\nThe workshop: ${page.url}\n\nTry the idea "let friends split a bill". Ctrl-C closes it${real ? `. Everything stays in ${dir}` : ' and removes the made-up project'}.\n`);
    if (process.argv.includes('--open') && process.platform === 'darwin') spawn('open', [page.url], { stdio: 'ignore' });
    process.once('SIGINT', () => w.close());
    process.once('SIGTERM', () => w.close());
    await w.closed;
  } else code = (await story()) ? 0 : 1;
} finally {
  page?.close();
  await w.close();
  if (real) console.log(`It cost $${w.spent().toFixed(2)}, as Claude Code counts it. The project: ${w.repo}`);
  else rmSync(dir, { recursive: true, force: true });
}
process.exit(code);

async function story() {
  const was = {};
  const tell = setInterval(() => {
    for (const c of Object.values(w.state().cards)) {
      if (was[c.id] === c.turn) continue;
      was[c.id] = c.turn;
      console.log(`  ${c.id} ${c.column.padEnd(9)} ${c.title}${c.why ? `\n                 ${c.why}` : ''}`);
    }
  }, 20);
  const press = async (id, option, words) => { console.log(`you: ${words}`); await w.choose(id, option); };
  console.log('you: Let friends split a bill');
  w.idea('Let friends split a bill');
  const idea = await until(() => w.state().ideas.i1?.column === 'Asking' && w.state().ideas.i1);
  console.log(`the planner asks: ${idea.asking.why}`);
  await press('i1', 'option0', 'The first person');
  await until(() => Object.keys(w.state().cards).length === 3);
  console.log('you: start all three');
  for (const id of Object.keys(w.state().cards)) w.move(id, 'ready');
  const done = await until(async () => {
    const cards = Object.values(w.state().cards);
    for (const c of cards) {
      if (c.column === 'Approve') await press(c.id, 'land', `merge ${c.id}`);
      if (c.column === 'Stuck') await press(c.id, 'again', `start ${c.id} again`);
    }
    return cards.filter((c) => c.column === 'Done').length === 3;
  });
  await new Promise((r) => setTimeout(r, 100));
  clearInterval(tell);
  console.log(`\nThe branch "${w.branch}" of the made-up project:\n${git(w.repo, 'log', '--graph', '--format=%s', w.branch)}\n\nmain: ${git(w.repo, 'log', '--format=%s', 'main')}`);
  return done;
}
