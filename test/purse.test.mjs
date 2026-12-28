// The money: every call sets its cap aside first, and nobody can spend what is set aside for another.
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { settle, spent, take } from '../src/purse.mjs';

const CAPPED = fileURLToPath(new URL('../agents/capped.mjs', import.meta.url));
const near = (a, b) => assert.ok(Math.abs(a - b) < 1e-9, `${a} is not ${b}`);
function home(t) {
  const dir = mkdtempSync(join(tmpdir(), 'purse-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}
/** Runs the capped `claude` over a made-up one that says how it was called. */
function call(dir, { args, script, total, limit = 3 }) {
  writeFileSync(join(dir, 'board.json'), JSON.stringify({ cards: { c1: { id: 'c1', column: 'Building', limit } } }));
  writeFileSync(join(dir, 'fake.mjs'), script ?? "console.log(JSON.stringify({ type: 'result', session_id: 's', total_cost_usd: 0.1, args: process.argv.slice(2) }));");
  writeFileSync(join(dir, 'config.json'), JSON.stringify({ home: dir, claude: [process.execPath, join(dir, 'fake.mjs')], total }));
  return new Promise((done) => execFile(process.execPath, [CAPPED, join(dir, 'config.json'), ...args], (e, out) => done(out.trim() ? JSON.parse(out) : null)));
}
const BUILD = ['-p', '## Your stage: build\n\nBuild it.', '--model', 'opus', '--max-budget-usd', '10'];

test('what is set aside counts until it is settled, and then the cost does', (t) => {
  const h = home(t);
  const a = take(h, { who: 'c1', job: 'build', cap: 1.5, limit: 2 });
  assert.equal(a.cap, 1.5);
  assert.equal(take(h, { who: 'c1', job: 'verify', cap: 1.5, limit: 2 }).cap, 0.5);
  assert.match(take(h, { who: 'c1', job: 'review', cap: 0.25, limit: 2 }).why, /c1 has reached its limit/);
  settle(h, a.id, { total: 0.4, session: 'one' });
  near(spent(h, 'c1'), 0.9);
  assert.match(take(h, { who: 'c2', job: 'build', cap: 1, limit: 2, total: 0.9 }).why, /the workshop has reached/);
});

test('a resumed session is not counted twice', (t) => {
  const h = home(t);
  settle(h, take(h, { who: 'c1', job: 'build', cap: 1 }).id, { total: 0.4, session: 'one' });
  settle(h, take(h, { who: 'c1', job: 'build', cap: 1 }).id, { total: 0.7, session: 'two', resumed: 'one' });
  near(spent(h, 'c1'), 0.7);
});

test("the factory's higher cap and model are replaced, and the reviewer gets a cap", async (t) => {
  const h = home(t);
  assert.deepEqual((await call(h, { args: BUILD })).args.slice(2, 6), ['--model', 'sonnet', '--max-budget-usd', '1.5']);
  assert.deepEqual((await call(h, { args: ['-p', '--system-prompt', 'You review'] })).args.slice(3), ['--max-budget-usd', '0.25', '--model', 'sonnet']);
  assert.match((await call(h, { args: BUILD })).args.at(-1), /never make a temporary file/);
  near(spent(h, 'c1'), 0.3);
});

test('six reviewers at once cannot spend more than what is left', async (t) => {
  const h = home(t);
  const got = await Promise.all(Array.from({ length: 6 }, () => call(h, { limit: 0.6, args: ['-p', '--system-prompt', 'You review'], script: "setTimeout(() => console.log(JSON.stringify({ type: 'result', total_cost_usd: 0.2, args: process.argv.slice(2) })), 1500);" })));
  const caps = got.filter((r) => r.args).map((r) => Number(r.args[r.args.indexOf('--max-budget-usd') + 1]));
  assert.ok(caps.reduce((a, b) => a + b, 0) <= 0.6 + 1e-9, String(caps));
  assert.ok(got.some((r) => r.is_error));
});

test('a call that dies counts as its whole cap, and an unknown one is not made', async (t) => {
  const h = home(t);
  assert.equal(await call(h, { args: BUILD, script: 'process.exit(3);' }), null);
  assert.equal(spent(h, 'c1'), 1.5);
  assert.match((await call(h, { args: ['-p', 'anything'] })).result, /no cap/);
});
