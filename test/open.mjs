// An open workshop on the made-up project, for the tests, and what they ask of it.
import assert from 'node:assert/strict';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { scripted, until } from '../src/scripted.mjs';
import { openWorkshop } from '../src/workshop.mjs';

export async function open(t, more = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'workshop-test-'));
  const at = scripted(dir, 0.01);
  const s = { at, w: await openWorkshop({ ...at, ...more }) };
  t.after(async () => { await s.w.close(); rmSync(dir, { recursive: true, force: true }); });
  s.card = (id) => s.w.state().cards[id];
  s.gets = async (id, column) => assert.ok(await until(() => s.card(id)?.column === column, 30_000), `${id} is not in ${column}: ${JSON.stringify(s.card(id))?.slice(0, 600)} ${s.w.log()}`);
  s.start = async (title) => { const n = Object.keys(s.w.state().cards).length; s.w.add({ title }); await until(() => Object.keys(s.w.state().cards).length > n); const id = Object.keys(s.w.state().cards).at(-1); s.w.move(id, 'ready'); return id; };
  return s;
}
