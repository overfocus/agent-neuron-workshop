// What is new on GitHub comes into the project branch when a person says so, and only if the tests pass on the two together.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { openProject } from '../src/project.mjs';
import { scripted } from '../src/scripted.mjs';
import { hub } from './hub.mjs';

test('the latest comes in when it is tested, and not when it breaks, clashes or has moved', { timeout: 60_000 }, async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'workshop-latest-'));
  const s = scripted(dir, 0.01);
  const h = hub(t, dir);
  const git = (...a) => execFileSync('git', ['-C', s.repo, ...a], { encoding: 'utf8' }).trim();
  git('remote', 'add', 'origin', 'git@github.com:example/bill.git');
  git('push', '-q', 'origin', 'main');
  // Another person's checkout.
  const other = join(dir, 'other');
  execFileSync('git', ['clone', '-q', join(dir, 'bare.git'), other]);
  const theirs = (...a) => execFileSync('git', ['-C', other, '-c', 'user.name=Ann', '-c', 'user.email=ann@example.com', ...a], { encoding: 'utf8' }).trim();
  const push = (file, text) => { writeFileSync(join(other, file), text); theirs('add', '-A'); theirs('commit', '-q', '-m', `Change ${file}`); theirs('push', '-q', '-f', 'origin', 'HEAD:main'); return theirs('rev-parse', 'HEAD'); };
  let w;
  t.after(async () => { await w?.close(); rmSync(dir, { recursive: true, force: true }); });
  const o = await openProject({ folder: s.repo, claude: s.claude, projects: join(dir, 'projects'), github: true });
  w = o.w;
  const u = new URL(o.page.url);
  const ask = async (path, body) => (await fetch(`${u.origin}${path}${u.search}`, body && { method: 'POST', body: JSON.stringify(body) })).json();
  const bring = async () => ask('/do', { do: 'latest', commit: (await ask('/latest')).commit });
  const main = git('rev-parse', 'main');

  assert.equal(w.github.state.behind, 0);
  assert.match((await bring()).why, /has all of it already/);

  const one = push('notes.md', 'one\n');
  await w.github.look();
  assert.equal(w.github.state.behind, 1);
  const p = await ask('/latest');
  assert.deepEqual([p.commits.length, p.rules, git('rev-parse', 'workshop')], [1, false, main]); // looking changes nothing
  assert.match(p.commits[0], /Ann: Change notes\.md/);
  assert.match((await ask('/do', { do: 'latest' })).why, /not what you were shown/);
  assert.deepEqual(await ask('/do', { do: 'latest', commit: p.commit }), { ok: true, commit: one }); // nothing of ours: no merge commit
  assert.deepEqual([git('rev-parse', 'workshop'), git('rev-parse', 'main'), w.github.state.behind], [one, main, 0]);

  push('test/broken.test.mjs', 'throw new Error("broken on GitHub");\n');
  assert.match((await bring()).why, /The tests fail on the merged code/);
  assert.equal(git('rev-parse', 'workshop'), one);
  assert.deepEqual([w.github.state.busy, git('worktree', 'list').split('\n').length], [false, 1]);

  // A change of ours to the same line.
  theirs('reset', '-q', '--hard', one);
  git('checkout', '-q', '-b', 'own', 'workshop');
  writeFileSync(join(s.repo, 'notes.md'), 'ours\n');
  git('commit', '-qam', 'Ours');
  git('branch', '-f', 'workshop', 'own');
  push('notes.md', 'theirs\n');
  assert.match((await bring()).why, /no longer fits the project branch: notes\.md/);

  theirs('reset', '-q', '--hard', one);
  push('factory.json', '{ "test": "npm test" }\n');
  assert.equal((await ask('/latest')).rules, true);
  assert.equal((await bring()).ok, true);
  assert.equal(git('show', 'workshop:notes.md'), 'ours');
  assert.equal(git('log', '-1', '--format=%s', 'workshop'), 'Bring in the latest of main');
  assert.equal(git('rev-parse', 'main'), main);
});
