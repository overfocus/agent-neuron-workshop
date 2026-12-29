// `start`, by a scripted person: from a folder without anything to one that can be opened.
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { guess, holdBack, start } from '../src/start.mjs';
import { hub } from './hub.mjs';

function world(t, files = {}) {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), 'workshop-start-')));
  const folder = join(dir, 'My bill');
  const s = { dir, folder, ...hub(t, dir), said: [] };
  mkdirSync(folder);
  s.write = (all) => { for (const [f, text] of Object.entries(all)) { mkdirSync(dirname(join(folder, f)), { recursive: true }); writeFileSync(join(folder, f), text); } };
  s.write(files);
  s.git = (...a) => execFileSync('git', ['-C', folder, ...a], { encoding: 'utf8' }).trim();
  // Whoever runs the tests has a name, and a new user does not.
  const mine = { GIT_CONFIG_GLOBAL: process.env.GIT_CONFIG_GLOBAL, GIT_CONFIG_NOSYSTEM: process.env.GIT_CONFIG_NOSYSTEM };
  Object.assign(process.env, { GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1' });
  t.after(() => { for (const [k, v] of Object.entries(mine)) if (v === undefined) delete process.env[k]; else process.env[k] = v; rmSync(dir, { recursive: true, force: true }); });
  /** Answers by the question; every other one with Enter. */
  s.start = (answers = {}, more = {}) => {
    s.said = [];
    s.questions = [];
    return start({
      folder, say: (l) => s.said.push(l), hand: () => { s.sign(); return true; },
      ask: async (q, or = '') => { s.questions.push(q); const a = Object.entries(answers).find(([k]) => q.includes(k)); return a ? a[1] : or; }, ...more,
    });
  };
  return s;
}
const ME = { 'Your name': 'Example', 'Your address': 'me@example.com' };
const KEY = `ghp_${'a1'.repeat(18)}`;

test('a folder gets a history, without what looks like a secret, and the second time nothing is asked again', async (t) => {
  const s = world(t, { 'src/a.c': 'int a;\n', Makefile: 'test:\n\ttrue\n', '.env': 'KEY=1\n', '.env.example': 'KEY=\n', 'deploy key.pem': 'x\n', 'src/config.js': `const k = '${KEY}';\n`, 'inner/x': '1' });
  execFileSync('git', ['init', '-q', join(s.folder, 'inner')]);
  assert.deepEqual(await s.start({ ...ME, dollars: '3' }), { repo: s.folder, dollars: 3, github: false });
  assert.deepEqual(s.git('ls-tree', '-r', '--name-only', 'HEAD').split('\n'), ['.env.example', '.gitignore', 'Makefile', 'factory.json', 'src/a.c']);
  assert.deepEqual(JSON.parse(s.git('show', 'HEAD:factory.json')), { test: 'make test', run: ['make'], locked: ['Makefile'] });
  assert.equal(s.git('status', '--porcelain'), '');
  for (const f of ['.env', 'deploy key.pem', 'src/config.js', 'inner/x']) assert.ok(existsSync(join(s.folder, f)), f);
  assert.match(s.said.join('\n'), /deploy key\.pem {2}looks like a secret[^]*src\/config\.js {2}has a key in it/);
  assert.ok(!s.said.join('\n').includes(KEY));
  assert.equal(s.asked('repo create').length, 0);

  const at = s.git('rev-parse', 'HEAD');
  await s.start();
  assert.deepEqual(s.questions.map((q) => q.slice(0, 12)), ['Do you want ', 'How many dol']);
  assert.equal(s.git('rev-parse', 'HEAD'), at);
});

test('a no saves nothing', async (t) => {
  const s = world(t, { a: '1' });
  assert.equal(await s.start({ 'Keep a history': 'n' }), undefined);
  assert.ok(!existsSync(join(s.folder, '.git')));
  assert.equal(await s.start({ ...ME, 'Save it?': 'n' }), undefined);
  assert.throws(() => s.git('rev-parse', '--verify', '-q', 'HEAD'));
  assert.equal(await s.start({ 'Your name': '' }, { folder: homedir() }), undefined);
  assert.match(s.said.join(), /more than one project|part of the project/);
});

test('on GitHub: signed in, a hidden address, private unless told, and sent only after a yes', async (t) => {
  const s = world(t, { 'package.json': '{ "scripts": { "test": "node --test" } }' });
  assert.equal((await s.start({ 'on GitHub too': 'y', 'Make My-bill on GitHub': 'n' })).github, false);
  assert.deepEqual([s.asked('repo create').length, s.there('for-each-ref')], [0, '']);
  assert.equal(s.git('log', '-1', '--format=%an %ae'), 'you 42+you@users.noreply.github.com');

  assert.equal((await s.start({ 'on GitHub too': 'y' })).github, true);
  assert.deepEqual(s.asked('repo create')[0].slice(2, 4), ['My-bill', '--private']);
  assert.equal(s.there('rev-parse', 'main'), s.git('rev-parse', 'HEAD'));
  assert.equal((await s.start()).github, true); // and again: it is there, and so is the label
  assert.deepEqual([s.asked('repo create').length, s.asked('label create').length], [1, 2]);
  assert.ok(!s.said.join().includes('could not be made'));
});

test('a secret that is in the history already is named before it goes to GitHub, and stays by default', async (t) => {
  const s = world(t, { 'package.json': '{ "scripts": { "test": "x" } }', '.env': 'KEY=1\n' });
  s.git('init', '-q', '-b', 'main');
  s.git('config', 'user.name', 'Example');
  s.git('config', 'user.email', 'me@example.com');
  s.git('add', '-A');
  s.git('commit', '-qm', 'all');
  s.sign();
  assert.equal((await s.start({ 'on GitHub too': 'y' })).github, false);
  assert.match(s.said.join('\n'), /would go to GitHub:\n {2}\.env/);
  assert.equal(s.asked('repo create').length, 0);
});

test('a project with a history gets only its factory.json saved, and nothing else of yours', async (t) => {
  const s = world(t, { 'Cargo.toml': '[package]\n' });
  s.git('init', '-q', '-b', 'main');
  s.git('config', 'user.name', 'Example');
  s.git('config', 'user.email', 'me@example.com');
  s.git('add', '-A');
  s.git('commit', '-qm', 'all');
  s.write({ 'half.rs': 'not done\n' });
  s.git('add', '-A');
  await s.start();
  assert.deepEqual(s.git('show', '--format=', '--name-only', 'HEAD').split('\n'), ['factory.json']);
  assert.equal(s.git('status', '--porcelain'), 'A  half.rs');
  assert.match(s.said.join('\n'), /1 change is not saved/);
});

test('a test command that cannot be used is said, and not written', async (t) => {
  const s = world(t, { a: '1' });
  assert.equal(await s.start({ ...ME, 'runs your tests': 'make && make test' }), undefined);
  assert.match(s.said.join(), /plain words/);
  assert.ok(!existsSync(join(s.folder, 'factory.json')));
});

test('what is held back, and what is guessed', (t) => {
  const s = world(t, { 'go.mod': '', 'id_rsa': '', '.env.example': '', 'keys.md': 'about keys\n' });
  assert.deepEqual(['id_rsa', '.env.example', 'keys.md', 'gone'].map((f) => Boolean(holdBack(s.folder, f))), [true, false, false, false]);
  assert.equal(guess(s.folder).test, 'go test ./...');
});

test('the command asks for a terminal', () => {
  const r = spawnSync(process.execPath, [fileURLToPath(new URL('../bin/workshop.mjs', import.meta.url)), 'start', 'x'], { input: '', encoding: 'utf8' });
  assert.match(r.stderr, /run it in a terminal/);
});
