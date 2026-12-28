// The whole workshop on the made-up project: the engine, both networks inside it, git and the project's own tests are
// real. Only the model is scripted.
import assert from 'node:assert/strict';
import { existsSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { scripted, until } from '../src/scripted.mjs';
import { servePage } from '../src/server.mjs';
import { git } from '../src/siblings.mjs';
import { openWorkshop } from '../src/workshop.mjs';

async function open(t, more = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'workshop-test-'));
  const at = scripted(dir, 0.01);
  const s = { at, w: await openWorkshop({ ...at, ...more }) };
  t.after(async () => { await s.w.close(); rmSync(dir, { recursive: true, force: true }); });
  s.card = (id) => s.w.state().cards[id];
  s.gets = async (id, column) => assert.ok(await until(() => s.card(id)?.column === column, 30_000), `${id} is not in ${column}: ${JSON.stringify(s.card(id))?.slice(0, 600)} ${s.w.log()}`);
  s.start = async (title) => { const n = Object.keys(s.w.state().cards).length; s.w.add({ title }); await until(() => Object.keys(s.w.state().cards).length > n); const id = Object.keys(s.w.state().cards).at(-1); s.w.move(id, 'ready'); return id; };
  return s;
}
const main = (repo) => git(repo, 'rev-parse', 'main');

test('from an idea to merged code: one card is sent back, one gets stuck, and main is not touched', { timeout: 90_000 }, async (t) => {
  const { w, at, card, gets } = await open(t);
  const before = main(at.repo);
  w.idea('Let friends split a bill');
  assert.ok(await until(() => w.state().ideas.i1?.column === 'Asking'));
  assert.deepEqual(await w.choose('i1', 'option0'), { ok: true });
  assert.ok(await until(() => Object.keys(w.state().cards).length === 3));
  for (const id of ['c2', 'c3', 'c4']) w.move(id, 'ready');

  await gets('c2', 'Approve');
  assert.equal(card('c2').tries, 2); // the reviewer sent the first one back
  assert.match(w.diff('c2'), /RangeError/);
  assert.equal(git(at.repo, 'rev-parse', 'workshop'), before); // nothing is merged without a yes
  await w.choose('c2', 'land');
  await gets('c3', 'Approve');
  await w.choose('c3', 'land');
  await gets('c4', 'Stuck');
  assert.match(card('c4').why, /locked tests/);
  await w.choose('c4', 'again');
  await gets('c4', 'Approve');
  w.move('c4', 'redo', { note: 'Say what a tip is' }); // a person sends it back, in their own words
  assert.ok(await until(() => card('c4').column === 'Approve' && card('c4').tries === 1 && /Say what a tip is/.test(w.diff('c4'))));
  await w.choose('c4', 'land');
  await gets('c4', 'Done');

  assert.deepEqual(git(at.repo, 'log', '--first-parent', '--format=%s', 'workshop').split('\n'), ['Add a tip to the total (c4)', 'Say what each person owes (c3)', 'Split a bill between people (c2)', 'What a meal costs']);
  assert.equal(card('c5').from, 'c3'); // a small finding came back as a card
  assert.equal(main(at.repo), before);
  assert.equal(git(at.repo, 'status', '--porcelain'), '');
  assert.ok(git(at.repo, 'rev-parse', 'feat/factory-c4-try1')); // the failed try is kept
});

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

test('an agent that dies leaves a stuck card, not a silent one', { timeout: 60_000 }, async (t) => {
  const s = await open(t);
  writeFileSync(join(s.at.agents, 'claude'), '#!/bin/sh\necho "not signed in" >&2\nexit 1\n');
  const id = await s.start('Say what each person owes');
  await s.gets(id, 'Stuck');
  assert.match(s.card(id).why, /"build" did not finish: tests: .*not signed in/);
});

test('it needs scripted agents, and a project branch that is not main', async () => {
  await assert.rejects(openWorkshop({ repo: '.', home: '/nowhere' }), /scripted agents only/);
  await assert.rejects(openWorkshop({ repo: '.', home: '/nowhere', agents: '/nowhere', branch: 'main' }), /cannot be main/);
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
