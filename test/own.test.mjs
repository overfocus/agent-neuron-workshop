// The workshop as a process of its own, and jobs given to other agents. All of them are made up, and free.
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { agent, choose, models, offers } from '../src/models.mjs';
import { spent } from '../src/purse.mjs';
import { scripted, until } from '../src/scripted.mjs';
import { open } from './open.mjs';

const at = (p) => fileURLToPath(new URL(p, import.meta.url));
const temp = (t) => { const d = mkdtempSync(join(tmpdir(), 'workshop-own-')); t.after(() => rmSync(d, { recursive: true, force: true })); return d; };
/** An agent of a person's own: a program that is asked in JSON, here one that hands the job to the scripted agent. */
const OWN = `
import { spawnSync } from 'node:child_process'; import { appendFileSync } from 'node:fs';
let s = ''; for await (const d of process.stdin) s += d; const q = JSON.parse(s);
appendFileSync(process.argv[2], JSON.stringify({ job: q.job, model: q.model, usd: q.usd, rule: q.system.includes('temporary file') }) + '\\n');
const args = q.job === 'review' ? ['-p', '--system-prompt', q.system] : ['-p', q.prompt];
const r = spawnSync(process.execPath, [process.argv[3], '0.01', ...args], { input: q.job === 'review' ? q.prompt : '', encoding: 'utf8' });
console.log(JSON.stringify({ answer: JSON.parse(r.stdout).structured_output, usd: 0.03 }));`;

test('a name is a model of Claude Code, or an agent and its model', (t) => {
  const file = join(temp(t), 'agents.json');
  assert.deepEqual(agent('opus', file), { by: 'claude', model: 'opus' });
  const o = agent('ollama:qwen3:8b', file);
  assert.deepEqual([o.by, o.model, o.free, o.env.ANTHROPIC_BASE_URL], ['ollama', 'qwen3:8b', true, 'http://127.0.0.1:11434']);
  assert.throws(() => agent('nobody:x', file), /no agent "nobody"/);
  assert.deepEqual(agent('claude:us.anthropic.some-v1:0', file).model, 'us.anthropic.some-v1:0');
  assert.equal(agent('ollama:hf.co/someone/some-model+x:Q4_K_M', file).model, 'hf.co/someone/some-model+x:Q4_K_M');
  assert.throws(() => agent('two words', file), /not the name of a model/);
  assert.throws(() => agent('--dangerously', file), /not the name of a model/);
  assert.throws(() => agent('openrouter:qwen/qwen3-coder', file), /needs a key/);
  writeFileSync(file, '{"openrouter": {"key": "made-up"}}');
  assert.deepEqual(agent('openrouter:qwen/qwen3-coder', file).env, { ANTHROPIC_BASE_URL: 'https://openrouter.ai/api', ANTHROPIC_API_KEY: '', ANTHROPIC_AUTH_TOKEN: 'made-up' });
  writeFileSync(file, '{"mine": {"command": "one string"}}');
  assert.throws(() => agent('mine:x', file), /not a list of words/);
});

test('what can be chosen is offered: Claude, yours, and what Ollama has', async (t) => {
  const file = join(temp(t), 'agents.json');
  writeFileSync(file, '{"mine": {"command": ["x"], "models": ["big", "small"]}, "broken": {"models": ["y"]}}');
  const server = http.createServer((q, r) => r.end(q.url === '/api/tags' ? '{"models":[{"name":"qwen3:8b"}]}' : '{"data":[{"id":"openai/gpt-oss-20b"}]}'));
  await new Promise((done) => server.listen(0, '127.0.0.1', done));
  t.after(() => server.close());
  assert.deepEqual(await offers(file, { ollama: server.address().port, lmstudio: server.address().port }), ['haiku', 'sonnet', 'opus', 'mine:big', 'mine:small', 'ollama:qwen3:8b', 'lmstudio:openai/gpt-oss-20b']);
  assert.deepEqual(await offers(join(file, 'none'), { ollama: 1, lmstudio: 1 }), ['haiku', 'sonnet', 'opus']);
});

test('a job can be given to another model, and back', (t) => {
  const home = temp(t);
  choose(home, 'build', 'opus');
  assert.deepEqual([models(home).build.who, models(home).tests.who], ['opus', 'sonnet']);
  choose(home, 'build', '');
  assert.equal(models(home).build.who, 'sonnet');
  assert.throws(() => choose(home, 'cook', 'opus'), /no job "cook"/);
});

test('an agent of your own builds a whole card, swapped while the workshop is open', { timeout: 60_000 }, async (t) => {
  const dir = temp(t);
  const asked = join(dir, 'asked.jsonl');
  writeFileSync(join(dir, 'own.mjs'), OWN);
  writeFileSync(join(dir, 'agents.json'), JSON.stringify({ mine: { command: [process.execPath, join(dir, 'own.mjs'), asked, at('../agents/claude.mjs')] } }));
  const s = await open(t, { agents: join(dir, 'agents.json') });
  s.w.give('build', 'mine:some-model');
  s.w.give('verify', 'mine:some-model');
  s.w.give('review', 'mine:some-model');
  const id = await s.start('Say what each person owes');
  await s.gets(id, 'Approve');
  const jobs = readFileSync(asked, 'utf8').trim().split('\n').map((l) => JSON.parse(l));
  assert.deepEqual([...new Set(jobs.map((j) => j.job))], ['build', 'verify', 'review']);
  assert.ok(jobs.every((j) => j.model === 'some-model'));
  assert.deepEqual([jobs[0].usd, jobs[0].rule], [1.5, true]);
  // The tests came from the scripted agent, for its pretend $0.20, and the rest cost what this one said.
  assert.ok(Math.abs(s.w.spent(id) - (0.2 + 0.03 * jobs.length)) < 1e-9, String(s.w.spent(id)));
});

test('one that fails says so on the card', { timeout: 30_000 }, async (t) => {
  const dir = temp(t);
  writeFileSync(join(dir, 'agents.json'), '{"mine": {"command": ["/bin/sh", "-c", "echo out of tokens >&2; exit 4"]}}');
  const s = await open(t, { agents: join(dir, 'agents.json') });
  s.w.give('tests', 'mine:x');
  const id = await s.start('Say what each person owes');
  await s.gets(id, 'Stuck');
  assert.match(JSON.stringify(s.card(id)), /mine: it ended with 4: out of tokens/);
});

test('a free agent needs no money, and another agent\'s session is not resumed', async (t) => {
  const home = temp(t);
  mkdirSync(join(home, 'spent'));
  writeFileSync(join(home, 'spent', 'a.json'), JSON.stringify({ who: 'c1', job: 'build', by: 'claude', cap: 1, usd: 1, total: 1, session: 'theirs' }));
  writeFileSync(join(home, 'board.json'), JSON.stringify({ cards: { c1: { id: 'c1', column: 'Building', limit: 1 } } }));
  writeFileSync(join(home, 'fake.mjs'), "console.log(JSON.stringify({ type: 'result', session_id: 's', total_cost_usd: 9, args: process.argv.slice(2), at: process.env.ANTHROPIC_BASE_URL }));");
  writeFileSync(join(home, 'config.json'), JSON.stringify({ home, claude: [process.execPath, join(home, 'fake.mjs')], total: 1, agents: join(home, 'none.json') }));
  choose(home, 'build', 'ollama:qwen3');
  const r = JSON.parse(await new Promise((done) => execFile(process.execPath, [at('../agents/capped.mjs'), join(home, 'config.json'), '-p', '## Your stage: build\n\nBuild it.', '--resume', 'theirs', '--fork-session', '--session-id', 'new'], (e, out) => done(out))));
  assert.deepEqual([r.total_cost_usd, r.at, spent(home)], [0, 'http://127.0.0.1:11434', 1]);
  assert.ok(!r.args.includes('--resume') && !r.args.includes('--fork-session') && r.args.includes('new'));
  assert.equal(r.args[r.args.indexOf('--model') + 1], 'qwen3');
});

test('it runs by itself, and is closed from anywhere', { timeout: 40_000 }, async (t) => {
  const dir = temp(t);
  const { repo, claude } = scripted(dir, 0.01);
  mkdirSync(join(dir, 'bin'));
  writeFileSync(join(dir, 'bin/claude'), `#!/bin/sh\nexec ${claude.map((w) => `'${w}'`).join(' ')} "$@"\n`);
  chmodSync(join(dir, 'bin/claude'), 0o755);
  const cli = (...a) => new Promise((done) => execFile(process.execPath, [at('../bin/workshop.mjs'), ...a], { env: { ...process.env, HOME: dir, PATH: `${join(dir, 'bin')}:${process.env.PATH}` } }, (e, out, err) => done({ code: e?.code ?? 0, text: out + err })));
  t.after(() => cli('close', repo, '--now'));
  assert.match((await cli('models', repo, 'plan=haiku')).text, /plan +haiku/);
  const o = await cli('open', repo, '--limit', '2');
  assert.equal(o.code, 0, o.text);
  assert.match(o.text, /may spend \$2\.00[\s\S]*runs by itself/);
  assert.doesNotMatch(o.text, /Ctrl-C/);
  assert.match((await cli('list')).text, /project\n +http:\/\/127\.0\.0\.1/);
  assert.match((await cli('open', repo)).text, /open already/);
  // The command that started it is over, and it answers.
  const u = new URL(/http:\S+/.exec(o.text)[0]);
  // A refusal is an answer like any other, so a program that expects a 200 gets to read why.
  const act = async (b) => { const r = await fetch(`${u.origin}/do${u.search}`, { method: 'POST', body: JSON.stringify(b) }); assert.equal(r.status, 200); return r.json(); };
  assert.deepEqual(await act({ do: 'idea', text: 'let friends split a bill' }), { ok: true });
  assert.match((await act({ do: 'model', job: 'build', who: 'nobody:x' })).why, /no agent/);
  const home = join(dir, '.agent-neuron-workshop/projects', readdirSync(join(dir, '.agent-neuron-workshop/projects'))[0]);
  assert.ok(await until(() => JSON.parse(readFileSync(join(home, 'board.json'), 'utf8')).ideas.i1?.column === 'Asking', 15_000));
  assert.match((await cli('close', repo)).text, /Closed/);
  assert.ok(!existsSync(join(home, 'open.json')));
  assert.match((await cli('close', repo)).text, /No workshop is open/);
});
