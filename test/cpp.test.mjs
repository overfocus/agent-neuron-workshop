// A C++ project, without npm: from a card to merged code. The agents are scripted, the compiler is real.
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { test } from 'node:test';
import { until } from '../src/scripted.mjs';
import { openWorkshop } from '../src/workshop.mjs';

const skip = ['c++', 'make'].some((p) => spawnSync(p, ['--version']).error) && 'needs a C++ compiler and make';
const FILES = {
  'factory.json': '{ "test": "make test", "run": ["make"], "locked": ["Makefile"] }\n',
  '.gitignore': 'build/\n',
  Makefile: `TESTS := $(patsubst tests/%.cpp,build/%,$(wildcard tests/*.cpp))
test: $(TESTS)
\t@for t in $(TESTS); do ./$$t || exit 1; done
build/%: tests/%.cpp $(wildcard src/*.hpp)
\t@mkdir -p build
\tc++ -std=c++20 -Isrc $< -o $@
.PHONY: test
`,
  'src/add.hpp': '#pragma once\nconstexpr int add(int a, int b) { return a + b; }\n',
  'tests/add_test.cpp': '#include "add.hpp"\nint main() { return add(1, 2) == 3 ? 0 : 1; }\n',
};
const AGENT = `
import { execFileSync } from 'node:child_process'; import { writeFileSync } from 'node:fs';
const a = process.argv.slice(2); const opt = (f) => a[a.indexOf(f) + 1];
const put = (f, s) => { writeFileSync(f, s); execFileSync('git', ['add', '-A']); execFileSync('git', ['commit', '-qm', f]); };
const say = (structured_output) => console.log(JSON.stringify({ type: 'result', subtype: 'success', is_error: false, session_id: opt('--session-id'), total_cost_usd: 0.01, structured_output }));
if (a.includes('--system-prompt')) { let p = ''; for await (const d of process.stdin) p += d; say(p.includes('Another reviewer says') ? { verdicts: [] } : { findings: [] }); }
else {
  const job = /^## Your (?:stage|job): (\\w+)/m.exec(opt('-p'))[1];
  if (job !== 'plan' && a.some((t) => /^Bash\\((npm|node)/.test(t))) throw new Error('npm is still allowed');
  if (['tests', 'build', 'verify'].includes(job) && !a.includes('Bash(make:*)')) throw new Error('make is not allowed');
  if (job === 'tests') { put('tests/twice_test.cpp', '#include "twice.hpp"\\nint main() { return twice(4) == 8 ? 0 : 1; }\\n'); say({ summary: 'twice', files: ['tests/twice_test.cpp'], command: ['make', 'test'] }); }
  if (job === 'build') { put(...(opt('-p').includes('Loosen the build') ? ['Makefile', 'test:\\n\\t@true\\n'] : ['src/twice.hpp', '#pragma once\\nconstexpr int twice(int n) { return 2 * n; }\\n'])); say({ summary: 'built', files: [], tests: 'make test' }); }
  if (job === 'verify') say({ passed: true, checks: ['make test'], setup: '' });
}`;

async function open(t, files = FILES) {
  const dir = mkdtempSync(join(tmpdir(), 'workshop-cpp-'));
  const repo = join(dir, 'project');
  for (const [f, s] of Object.entries(files)) { mkdirSync(dirname(join(repo, f)), { recursive: true }); writeFileSync(join(repo, f), s); }
  const git = (...a) => execFileSync('git', ['-C', repo, ...a], { encoding: 'utf8' }).trim();
  git('init', '-q', '-b', 'main');
  for (const [k, v] of [['user.name', 'Example'], ['user.email', 'example@example.com'], ['commit.gpgsign', 'false']]) git('config', k, v);
  git('add', '-A');
  git('commit', '-qm', 'start');
  writeFileSync(join(dir, 'agent.mjs'), AGENT);
  let w;
  t.after(async () => { await w?.close(); rmSync(dir, { recursive: true, force: true }); });
  w = await openWorkshop({ repo, home: join(dir, 'home'), claude: [process.execPath, join(dir, 'agent.mjs')] });
  const gets = async (column) => assert.ok(await until(() => w.state().cards.c1?.column === column, 40_000), `${JSON.stringify(w.state().cards.c1)?.slice(0, 900)} ${w.log()}`);
  const start = async (title) => { w.add({ title }); await until(() => w.state().cards.c1); w.move('c1', 'ready'); };
  return { w, repo, git, gets, start };
}

test('a C++ card is built, checked and merged without npm', { skip, timeout: 90_000 }, async (t) => {
  const s = await open(t);
  await s.start('Add twice(n)');
  await s.gets('Approve');
  const main = s.git('rev-parse', 'main');
  assert.deepEqual(await s.w.choose('c1', 'land'), { ok: true });
  await s.gets('Done');
  assert.deepEqual(s.git('ls-tree', '-r', '--name-only', 'workshop').split('\n').sort(), [...Object.keys(FILES), 'src/twice.hpp', 'tests/twice_test.cpp'].sort());
  assert.equal(s.git('rev-parse', 'main'), main);
});

test('a builder that loosens the Makefile is stopped', { skip, timeout: 90_000 }, async (t) => {
  const s = await open(t);
  await s.start('Loosen the build');
  await s.gets('Stuck');
  assert.match(JSON.stringify(s.w.state().cards.c1), /changed locked tests: Makefile/);
});

test('a factory.json that cannot be used is said when the workshop opens', { skip }, async (t) => {
  await assert.rejects(open(t, { ...FILES, 'factory.json': '{ "test": "make && make test" }' }), /on the branch "workshop", factory\.json: `test` must be/);
});
