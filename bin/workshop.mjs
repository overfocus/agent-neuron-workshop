#!/usr/bin/env node
// The workshop on a project of yours, with Claude on your account.
//
//   node bin/workshop.mjs <project folder> --limit 3      agents may spend $3 from now until it is closed
//   node bin/workshop.mjs <project folder>                look at the board, write cards, merge. No agent is asked
//
//   --branch <name>   where finished cards go, chosen the first time (default: workshop)
//   --open            open the page (macOS)
//
// Ctrl-C closes it. The same command opens it again where it was.
import { spawn } from 'node:child_process';
import { existsSync } from 'node:fs';
import { delimiter, join } from 'node:path';
import { parseArgs } from 'node:util';
import { openProject } from '../src/project.mjs';

const fail = (why) => { console.error(why); process.exit(2); };
let given;
try {
  given = parseArgs({ allowPositionals: true, options: { limit: { type: 'string' }, branch: { type: 'string' }, open: { type: 'boolean' } } });
} catch (e) { fail(e.message); }
const { values, positionals: [folder, ...more] } = given;
if (!folder || more.length) fail('usage: node bin/workshop.mjs <project folder> [--limit <dollars>] [--branch <name>] [--open]');
const dollars = values.limit === undefined ? 0 : Number(values.limit);
if (values.limit !== undefined && !(dollars > 0)) fail('--limit is a number of dollars, such as 3');
const claude = (process.env.PATH ?? '').split(delimiter).map((d) => join(d, 'claude')).find((f) => existsSync(f));
if (dollars && !claude) fail('claude is not installed');

try {
  const { w, page, again } = await openProject({ folder, claude: [claude ?? 'claude'], dollars, branch: values.branch });
  const before = w.spent();
  console.log(`\nThe workshop on ${w.repo}: ${page.url}\n
${again ? 'It goes on where it was closed.' : 'This is its first time here.'} Finished cards go into the branch "${w.branch}".
${dollars ? `Agents may spend $${dollars.toFixed(2)} until you close it` : 'No agent is asked: add --limit <dollars> for that'}. Ctrl-C closes it.\n`);
  if (values.open && process.platform === 'darwin') spawn('open', [page.url], { stdio: 'ignore' });
  for (const s of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.once(s, () => w.close());
  await w.closed;
  console.log(`Closed. This time it cost $${(w.spent() - before).toFixed(2)}, and $${w.spent().toFixed(2)} in all, as Claude Code counts it.`);
} catch (e) { fail(e.message); }
