#!/usr/bin/env node
// A workshop on a made-up project, with scripted agents: free, and nothing of yours is touched.
//
//   npm run demo                  opens the page: you are the one who decides
//   npm run demo -- --headless    a scripted person decides, and the story is printed
import { spawn } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { scripted, until } from '../src/scripted.mjs';
import { servePage } from '../src/server.mjs';
import { git } from '../src/siblings.mjs';
import { openWorkshop } from '../src/workshop.mjs';

const headless = process.argv.includes('--headless');
const dir = mkdtempSync(join(tmpdir(), 'workshop-'));
const at = scripted(dir, headless ? 0.05 : 1);
const w = await openWorkshop(at);
const page = headless ? null : await servePage(w, { note: 'A made-up project, scripted agents, pretend costs.' });
let code = 0;
try {
  if (page) {
    console.log(`\nThe workshop: ${page.url}\n\nTry the idea "let friends split a bill". Ctrl-C closes it and removes the made-up project.\n`);
    if (process.argv.includes('--open') && process.platform === 'darwin') spawn('open', [page.url], { stdio: 'ignore' });
    process.once('SIGINT', () => w.close());
    process.once('SIGTERM', () => w.close());
    await w.closed;
  } else code = (await story()) ? 0 : 1;
} finally {
  page?.close();
  await w.close();
  rmSync(dir, { recursive: true, force: true });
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
