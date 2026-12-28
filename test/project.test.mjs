// The workshop on a project: found again by where the project is, open once at a time, and free unless money is given.
import assert from 'node:assert/strict';
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { openProject } from '../src/project.mjs';
import { scripted, until } from '../src/scripted.mjs';
import { git } from '../src/siblings.mjs';

function made(t) {
  const dir = mkdtempSync(join(tmpdir(), 'workshop-project-'));
  const s = { dir, ...scripted(dir, 0.01), last: undefined };
  s.open = async (more = {}) => (s.last = await openProject({ folder: s.repo, claude: s.claude, projects: join(dir, 'projects'), ...more }));
  t.after(async () => { await s.last?.w.close(); rmSync(dir, { recursive: true, force: true }); });
  return s;
}
const only = (w) => Object.values(w.state().cards)[0];

test('closed and opened again, it goes on where it was, with new money', { timeout: 40_000 }, async (t) => {
  const s = made(t);
  const first = await s.open({ dollars: 2 });
  first.w.add({ title: 'Say what each person owes' });
  await until(() => only(first.w));
  first.w.move(only(first.w).id, 'ready');
  assert.ok(await until(() => only(first.w).column === 'Approve', 25_000), JSON.stringify(only(first.w)));
  const { url } = JSON.parse(readFileSync(join(first.home, 'open.json'), 'utf8'));
  assert.equal(url, first.page.url);
  await assert.rejects(s.open({ folder: join(s.repo, 'src') }), /open already/); // the same project, from a folder in it
  await first.w.close();
  assert.ok(await until(() => !existsSync(join(first.home, 'open.json')), 2000));

  await assert.rejects(s.open({ branch: 'other' }), /chosen the first time/);
  const second = await s.open(); // no money: a merge needs none
  assert.deepEqual([second.again, second.home], [true, first.home]);
  assert.equal(second.w.total, first.w.spent());
  assert.ok(await until(async () => (await second.w.choose(only(second.w).id, 'land')).ok));
  assert.ok(await until(() => only(second.w).column === 'Done'));
  assert.match(git(s.repo, 'log', '-1', '--format=%s', 'workshop'), /Say what each person owes/);
});

test('without money no agent is asked, and the board says why', { timeout: 20_000 }, async (t) => {
  const s = made(t);
  const { w } = await s.open({ claude: ['/bin/sh', '-c', `touch '${s.dir}/asked'`] });
  w.idea('Anything');
  assert.ok(await until(() => w.state().ideas.i1?.column === 'Asking'));
  assert.match(w.state().ideas.i1.why, /reached its limit of \$0\.00/);
  assert.ok(!existsSync(join(s.dir, 'asked')));
});

test('a folder without git, or without a commit, is refused', async (t) => {
  const s = made(t);
  await assert.rejects(s.open({ folder: s.dir }), /not in a git repository/);
  git(s.dir, 'init', '-q', join(s.dir, 'empty'));
  await assert.rejects(s.open({ folder: join(s.dir, 'empty') }), /no commit yet/);
});
