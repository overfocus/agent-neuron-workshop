// Issues in, a pull request out. GitHub is a bare repository and a made-up `gh` that writes down what it was asked.
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { cardOf } from '../src/github.mjs';
import { openProject } from '../src/project.mjs';
import { scripted, until } from '../src/scripted.mjs';
import { hub } from './hub.mjs';

const issue = (number, title, body, { by = 'you', edited = null } = {}) => ({ number, title, body, lastEditedAt: edited, timelineItems: { nodes: [{ __typename: 'LabeledEvent', createdAt: '2026-12-01T10:00:00Z', actor: { login: by }, label: { name: 'workshop' } }] } });

function world(t, issues = [], base = 'main') {
  const dir = mkdtempSync(join(tmpdir(), 'workshop-github-'));
  const s = { dir, ...scripted(dir, 0.01), projects: join(dir, 'projects') };
  Object.assign(s, hub(t, dir, { issues, base }));
  s.git = (...a) => execFileSync('git', ['-C', s.repo, ...a], { encoding: 'utf8' }).trim();
  s.git('config', 'remote.origin.url', 'git@github.com:example/bill.git');
  s.git('config', 'remote.origin.fetch', '+refs/heads/*:refs/remotes/origin/*');
  s.git('push', '-q', 'origin', 'main');
  s.open = async (more = {}) => (s.last = await openProject({ folder: s.repo, claude: s.claude, projects: s.projects, ...more }));
  t.after(async () => { await s.last?.w.close(); rmSync(dir, { recursive: true, force: true }); });
  return s;
}
const cards = (w) => Object.values(w.state().cards);
const flag = (a, f) => a[a.indexOf(f) + 1];

test('the boxes of an issue are its checks', () => {
  assert.deepEqual(cardOf({ key: 'example/bill#7', ask: 'Add a tip\n\nPlease.\n- [ ] 10 percent\n* [x] rounded', title: 'x' }), { title: 'Add a tip', text: 'Please.\n- [ ] 10 percent\n* [x] rounded', checks: ['10 percent', 'rounded'], issue: 7 });
});

test('an issue becomes a card, is built, and goes out as a pull request that closes it', { timeout: 60_000 }, async (t) => {
  const s = world(t, [
    issue(5, 'Say what each person owes', '- [ ] owes("Ann", 334) is "Ann owes 3.34"'),
    issue(6, 'Labelled by another', 'x', { by: 'someone' }),
    issue(7, 'Changed since', 'x', { edited: '2026-12-02T10:00:00Z' }),
  ]);
  const { w, page } = await s.open({ dollars: 2, github: true });
  const u = new URL(page.url);
  const ask = async (path, body) => (await fetch(`${u.origin}${path}${u.search}`, body && { method: 'POST', body: JSON.stringify(body) })).json();

  assert.ok(await until(() => cards(w).length));
  await w.github.look(); // again: it is not doubled
  await new Promise((r) => setTimeout(r, 300));
  assert.deepEqual(cards(w).map((c) => [c.issue, c.from, c.column, c.checks.length]), [[5, '#5', 'Backlog', 1]]);
  assert.equal(w.spent(), 0); // nothing starts by itself
  assert.match(w.github.state.notes.join('\n'), /#6 was not labelled by you[^]*#7 was edited after it was labelled/);

  const none = await ask('/publish');
  assert.deepEqual([none.ok, none.commits], [true, []]);
  assert.match((await ask('/do', { do: 'publish', commit: none.commit })).why, /has all of it already/);

  w.move('c1', 'ready');
  assert.ok(await until(() => cards(w)[0].column === 'Approve', 30_000), JSON.stringify(cards(w)[0]));
  await w.choose('c1', 'land');
  assert.ok(await until(() => cards(w)[0].column === 'Done', 20_000));
  assert.throws(() => s.there('rev-parse', '--verify', '-q', 'workshop')); // merged here, and nothing went out

  const main = s.there('rev-parse', 'main');
  const p = await ask('/publish');
  assert.deepEqual([p.slug, p.visibility, p.cards, p.pr], ['example/bill', 'public', [{ id: 'c1', title: 'Say what each person owes', issue: 5 }], undefined]);
  assert.equal(p.commits.length, 1);
  assert.match((await ask('/do', { do: 'publish', commit: 'another' })).why, /not what you were shown/);
  assert.match((await ask('/do', { do: 'publish' })).why, /not what you were shown/);
  assert.throws(() => s.there('rev-parse', '--verify', '-q', 'workshop'));
  assert.deepEqual(await ask('/do', { do: 'publish', commit: p.commit }), { ok: true, url: 'https://github.com/example/bill/pull/12' });
  assert.deepEqual([s.there('rev-parse', 'workshop'), s.there('rev-parse', 'main')], [p.commit, main]);
  const [made] = s.asked('pr create');
  assert.deepEqual([flag(made, '-R'), flag(made, '--head'), flag(made, '--base'), flag(made, '--title')], ['example/bill', 'workshop', 'main', 'Say what each person owes']);
  assert.match(flag(made, '--body'), /closes #5/);

  await ask('/do', { do: 'publish', commit: p.commit }); // the pull request is there: it is brought up to date
  assert.deepEqual([s.asked('pr create').length, s.asked('pr edit').length], [1, 1]);

  // Somebody else pushed to the branch meanwhile: that is not overwritten.
  const other = s.there('commit-tree', 'main^{tree}', '-m', 'theirs');
  s.there('update-ref', 'refs/heads/workshop', other);
  assert.equal((await ask('/do', { do: 'publish', commit: p.commit })).ok, false);
  assert.equal(s.there('rev-parse', 'workshop'), other);
});

test('it is remembered, forgotten when told, and off without the flag', { timeout: 30_000 }, async (t) => {
  const s = world(t);
  for (const [github, on] of [[undefined, false], [true, true], [undefined, true], [false, false], [undefined, false]]) {
    const { w } = await s.open({ github });
    assert.equal(Boolean(w.github), on);
    await w.close();
  }
  const before = s.asked('repo view').length;
  await s.open();
  assert.equal(s.asked('repo view').length, before);
});

test('it is refused without GitHub, and where the project branch is the default one', { timeout: 20_000 }, async (t) => {
  const s = world(t, [], 'workshop');
  await assert.rejects(s.open({ github: true }), /is the default branch of example\/bill/);
  s.put('base.json', 'main');
  s.git('config', 'remote.origin.pushurl', 'git@github.com:another/place.git');
  await assert.rejects(s.open({ github: true }), /pushed to git@github\.com:another\/place/);
  s.git('config', '--unset', 'remote.origin.pushurl');
  s.git('config', 'remote.origin.url', 'https://someone:secret@example.com/bill.git');
  await assert.rejects(s.open({ github: true }), (e) => /needs a remote "origin" on github\.com/.test(e.message) && !e.message.includes('secret'));
  assert.ok(!existsSync(join(s.projects, 'open.json')));
});

test('the command shows it first, and pushes only with --yes', { timeout: 30_000 }, async (t) => {
  const s = world(t);
  const cli = (...a) => spawnSync(process.execPath, [fileURLToPath(new URL('../bin/workshop.mjs', import.meta.url)), ...a], { encoding: 'utf8', env: { ...process.env, HOME: s.dir } });
  t.after(() => cli('close', s.repo, '--now'));
  const opened = cli('open', s.repo, '--github');
  assert.equal(opened.status, 0, opened.stderr);
  writeFileSync(join(s.repo, 'mine.txt'), 'never pushed\n');
  s.git('checkout', '-q', '-b', 'own');
  s.git('add', '-A');
  s.git('commit', '-q', '-m', 'A commit of your own');
  s.git('branch', '-f', 'workshop', 'own');
  const shown = cli('publish', s.repo);
  assert.match(shown.stdout, /example\/bill \(public\)[^]*A commit of your own[^]*Nothing was pushed/, shown.stderr);
  assert.throws(() => s.there('rev-parse', '--verify', '-q', 'workshop'));
  assert.match(cli('publish', s.repo, '--yes').stdout, /Published: https:/);
  assert.equal(s.there('rev-parse', 'workshop'), s.git('rev-parse', 'own'));
});
