// The same workshop where something is in the way.
import assert from 'node:assert/strict';
import { existsSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import { join } from 'node:path';
import { test } from 'node:test';
import { until } from '../src/scripted.mjs';
import { servePage } from '../src/server.mjs';
import { git } from '../src/siblings.mjs';
import { openWorkshop } from '../src/workshop.mjs';
import { open } from './open.mjs';

test('closed while a question is open, and opened again: the question is asked again', { timeout: 60_000 }, async (t) => {
  const s = await open(t);
  const id = await s.start('Say what each person owes');
  await s.gets(id, 'Approve');
  const { turn } = s.card(id);
  await s.w.close();
  s.w = await openWorkshop(s.at);
  assert.ok(await until(() => s.card(id).turn > turn));
  assert.ok(await until(async () => (await s.w.choose(id, 'land')).ok));
  await s.gets(id, 'Done');
});

test('it does not move a branch that is checked out, nor merge what fails with the rest', { timeout: 60_000 }, async (t) => {
  const s = await open(t);
  const id = await s.start('Say what each person owes');
  await s.gets(id, 'Approve');
  git(s.at.repo, 'switch', '-q', 'workshop');
  await s.w.choose(id, 'land');
  await s.gets(id, 'Stuck');
  assert.match(s.card(id).why, /checked out/);

  // Meanwhile somebody commits a test to the project branch that this card breaks.
  writeFileSync(join(s.at.repo, 'test/none.test.mjs'), "import { existsSync } from 'node:fs';\nimport { test } from 'node:test';\ntest('no owes yet', () => { if (existsSync('src/owes.mjs')) throw new Error('no'); });\n");
  git(s.at.repo, 'add', '-A');
  git(s.at.repo, 'commit', '-q', '-m', 'A test it breaks');
  git(s.at.repo, 'switch', '-q', 'main');
  const tip = git(s.at.repo, 'rev-parse', 'workshop');
  await s.w.choose(id, 'on');
  await s.gets(id, 'Approve');
  await s.w.choose(id, 'land');
  await s.gets(id, 'Stuck');
  assert.match(s.card(id).why, /tests fail on the merged code/);
  assert.equal(git(s.at.repo, 'rev-parse', 'workshop'), tip);
  assert.ok(!existsSync(join(s.at.home, 'work/merge')));
});

test('tests that cannot be locked because of a file left behind are kept, not paid for again', { timeout: 60_000 }, async (t) => {
  const s = await open(t);
  const id = await s.start('Leave a file behind');
  await s.gets(id, 'Stuck');
  assert.match(s.card(id).why, /not committed:\s+\?\? src\/leftover\.mjs/);
  assert.deepEqual(s.card(id).asking.buttons.map(([b]) => b), ['keep', 'again', 'drop']);
  // A workshop that was closed on such a card offers it too.
  await s.w.close();
  s.w = await openWorkshop(s.at);
  const asked = s.w.spent(id);
  assert.ok(await until(async () => (await s.w.choose(id, 'keep')).ok));
  await s.gets(id, 'Approve');
  assert.ok(s.w.spent(id) - asked < 0.6, 'the tests were written again');
  assert.deepEqual(s.card(id).task.tests.files, [`test/${id}.test.mjs`]);
  assert.ok(!s.w.diff(id).includes('leftover'));
  assert.ok(existsSync(join(s.at.home, 'left', `${id}-1`, 'src/leftover.mjs')));
});

test('an agent that dies leaves a stuck card, not a silent one', { timeout: 60_000 }, async (t) => {
  const s = await open(t, { claude: ['/bin/sh', '-c', 'echo "not signed in" >&2; exit 1'] });
  const id = await s.start('Say what each person owes');
  await s.gets(id, 'Stuck');
  assert.match(s.card(id).why, /"build" did not finish: tests: .*not signed in/);
});

test('it has to be told which claude to run, and a project branch that is not main', async () => {
  await assert.rejects(openWorkshop({ repo: '.', home: '/nowhere' }), /which `claude`/);
  await assert.rejects(openWorkshop({ repo: '.', home: '/nowhere', claude: ['x'], branch: 'main' }), /cannot be main/);
});

test('the page answers only to its own address', { timeout: 30_000 }, async (t) => {
  const { w } = await open(t);
  const page = await servePage(w);
  t.after(() => page.close());
  const status = (url, headers = {}) => new Promise((done, fail) => http.get(url, { headers }, (r) => { r.resume(); done(r.statusCode); }).on('error', fail));
  assert.equal(await status(page.url), 200);
  assert.equal(await status(page.url.replace(/t=.*/, 't=no')), 403);
  assert.equal(await status(page.url, { host: 'example.com' }), 403);
});

test('a card stops at its limit, between steps and inside them', { timeout: 30_000 }, async (t) => {
  const s = await open(t, { limit: 0.52 }); // tests 0.20, code 0.30: nothing is left for the check
  const id = await s.start('Say what each person owes');
  await s.gets(id, 'Stuck');
  assert.match(s.card(id).why, /verify: .*c1 has reached its limit of \$0\.52/);
  assert.deepEqual(s.card(id).asking.buttons.map(([b]) => b), ['more', 'drop']);
  assert.ok(s.w.spent(id) <= 0.52);
});
