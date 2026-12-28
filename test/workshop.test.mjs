// The whole workshop on the made-up project: the engine, both networks inside it, git and the project's own tests are
// real. Only the model is scripted.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { until } from '../src/scripted.mjs';
import { git } from '../src/siblings.mjs';
import { open } from './open.mjs';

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
  assert.ok(Math.abs(w.spent('c2') - 1.1) < 0.01, `c2 cost ${w.spent('c2')}`); // two builds: every call was counted, the reviewers' too
  assert.equal(main(at.repo), before);
  assert.equal(git(at.repo, 'status', '--porcelain'), '');
  assert.ok(git(at.repo, 'rev-parse', 'feat/factory-c4-try1')); // the failed try is kept
});
