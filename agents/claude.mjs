#!/usr/bin/env node
// The scripted agents: a program that is called as `claude` is, and answers from a script. Free, and the same every time.
// What it writes is real: the files, the commits, and the tests that then fail or pass. Its costs are pretend.
//
// Its first argument is how slow it is, 1 being for people to watch.
// It knows three cards of the made-up project (demo/project). For any other card it writes a placeholder.
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname } from 'node:path';

const [pace, ...args] = process.argv.slice(2);
const opt = (f) => (args.includes(f) ? args[args.indexOf(f) + 1] : undefined);
const git = (...a) => execFileSync('git', a, { encoding: 'utf8' }).trim();
const write = (file, text) => { mkdirSync(dirname(file) || '.', { recursive: true }); writeFileSync(file, text); };
const commit = (message) => { git('add', '-A'); git('commit', '-q', '-m', message); };
const wait = (ms) => new Promise((r) => setTimeout(r, ms * Number(pace)));
const head = "import assert from 'node:assert/strict';\nimport { test } from 'node:test';\n";

const SPLIT = `/** Each person's share of a bill, in cents. The first ones pay the cents that are left over. */
export function split(cents, people) {
  if (!(people > 0)) throw new RangeError('a bill needs somebody to pay it');
  const share = Math.floor(cents / people);
  return Array.from({ length: people }, (_, i) => share + (i < cents % people ? 1 : 0));
}
`;
const CARDS = [
  {
    card: { title: 'Split a bill between people', text: 'Add split(cents, people) in src/split.mjs. The shares add up to the bill to the cent.', checks: ['1000 cents for 3 people is 334, 333 and 333', 'The shares always add up to the bill'] },
    test: ['test/split.test.mjs', `${head}import { split } from '../src/split.mjs';\n\ntest('the first ones pay the cents left over', () => assert.deepEqual(split(1000, 3), [334, 333, 333]));\ntest('the shares add up', () => assert.equal(split(9999, 7).reduce((a, b) => a + b), 9999));\n`],
    // The first try hides a mistake, so that there is something for the reviewer to find.
    build: (t) => write('src/split.mjs', t.findings?.length ? SPLIT : SPLIT.replace("  if (!(people > 0)) throw new RangeError('a bill needs somebody to pay it');\n", '').replace('  return Array', '  try {\n    return Array').replace('0));\n}', '0));\n  } catch {\n    return [];\n  }\n}')),
  },
  {
    card: { title: 'Say what each person owes', text: 'Add owes(name, cents) in src/owes.mjs: one line of text for one person.', checks: ['owes("Ann", 334) is "Ann owes 3.34"'] },
    test: ['test/owes.test.mjs', `${head}import { owes } from '../src/owes.mjs';\n\ntest('one line for one person', () => assert.equal(owes('Ann', 334), 'Ann owes 3.34'));\n`],
    build: () => write('src/owes.mjs', "/** One line for one person. */\nexport function owes(name, cents) {\n  const who = name ?? 'Somebody';\n  return `${who} owes ${(cents / 100).toFixed(2)}`;\n}\n"),
  },
  {
    card: { title: 'Add a tip to the total', text: 'total(items, percent) adds a tip, rounded to the cent. Without a percent it stays as it is.', checks: ['2050 cents with a tip of 10 is 2255', 'Without a tip nothing changes'] },
    test: ['test/tip.test.mjs', `${head}import { total } from '../src/total.mjs';\n\ntest('a tip is added', () => assert.equal(total([{ cents: 2050 }], 10), 2255));\n`],
    // The first try changes an older test, which is locked. That ends it, and a person is asked.
    build(t) {
      write('src/total.mjs', '/** What a meal costs, in cents, with a tip in percent. */\nexport const total = (items, percent = 0) => Math.round(items.reduce((sum, item) => sum + item.cents, 0) * (1 + percent / 100));\n');
      if (!git('branch', '--list', `feat/factory-${t.id}-try1`)) write('test/total.test.mjs', readFileSync('test/total.test.mjs', 'utf8').replace('2050', '2051'));
    },
  },
];
const known = (t) => CARDS.find((c) => t.ask.startsWith(c.card.title)) ?? {
  test: [`test/${t.id}.test.mjs`, `${head}import { done } from '../src/${t.id}.mjs';\n\ntest('the placeholder is there', () => assert.equal(done, true));\n`],
  build: () => write(`src/${t.id}.mjs`, `// A placeholder: the scripted agents cannot build this card.\nexport const done = true;\n`),
};

const JOBS = {
  plan(prompt) {
    const { idea, answers } = JSON.parse(prompt.slice(prompt.lastIndexOf('\n\n{') + 2));
    if (!/\bbill\b/i.test(idea)) return { question: '', options: [], cards: [{ title: idea.slice(0, 80), text: idea, checks: ['It does what the idea asks'] }] };
    if (!answers.length) return { question: 'A bill of 10.00 for three people does not divide evenly. Who pays the extra cent?', options: ['The first person', 'Nobody: round down'], cards: [] };
    return { question: '', options: [], cards: CARDS.map((c) => c.card) };
  },
  tests(prompt, t) {
    const [file, text] = known(t).test;
    if (!t.testsProblem) {
      write(file, text);
      commit(`Tests: ${t.ask.split('\n')[0]}`);
    }
    // As a real one did: it made a file to try its tests with, and was not allowed to delete it.
    if (t.ask.startsWith('Leave a file behind')) write('src/leftover.mjs', '// only for trying the tests\n');
    return { summary: 'scripted tests', files: [file], command: ['node', '--test', file] };
  },
  build(prompt, t) {
    known(t).build(t);
    // Sent back with a wish the script does not know: it leaves a note, so that there is something to commit.
    if (!git('status', '--porcelain')) write(`docs/${t.id}.md`, `The scripted agents cannot do this, but heard it: ${t.findings?.join(' ')} (build ${t.builds + 1})\n`);
    commit(`${t.findings?.length ? 'Mend' : 'Build'}: ${t.ask.split('\n')[0]}`);
    return { summary: 'scripted build', files: git('diff', '--name-only', 'HEAD~1').split('\n'), tests: 'left to the factory' };
  },
  verify: (prompt, t) => ({ passed: true, checks: t.spec.checks, setup: '' }),
};

function review(prompt) {
  if (prompt.includes('Another reviewer says')) return { verdicts: [...prompt.matchAll(/^Problem (\d+)/gm)].map((m) => ({ id: Number(m[1]), stands: true, why: 'The lines show it.' })) };
  const path = (l) => prompt.slice(0, prompt.indexOf(l)).match(/src\/[\w-]+\.mjs/g)?.at(-1) ?? '';
  const found = [
    ['  } catch {', true, 'With nobody to pay, the bill is split into nothing and no one is told.'],
    ["  const who = name ?? 'Somebody';", false, 'A missing name is printed as "Somebody", so the mistake is easy to overlook.'],
  ].filter(([l]) => prompt.includes(l) && prompt.includes('Do these error paths'));
  return { findings: found.map(([l, serious, problem]) => ({ serious, path: path(l), quote: l, problem })) };
}

const answer = (structured_output, usd) => console.log(JSON.stringify({ type: 'result', subtype: 'success', is_error: false, session_id: opt('--session-id') ?? 'none', total_cost_usd: usd, structured_output }));
if (args.includes('--system-prompt')) {
  let prompt = '';
  for await (const d of process.stdin) prompt += d;
  await wait(1500);
  answer(review(prompt), 0.05);
} else {
  const prompt = opt('-p');
  const job = /^## Your (?:stage|job): (\w+)/m.exec(prompt)[1];
  const task = job === 'plan' ? undefined : JSON.parse(prompt.slice(prompt.indexOf('The task, as it reaches you:\n\n') + 30));
  await wait({ plan: 2000, tests: 2000, build: 3500, verify: 1500 }[job]);
  // As the real one does, a resumed session reports its whole cost.
  answer(JOBS[job](prompt, task), (task?.totals?.[opt('--resume')] ?? 0) + { plan: 0.1, tests: 0.2, build: 0.3, verify: 0.1 }[job]);
}
