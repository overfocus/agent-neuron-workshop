// The board's rules, without an engine: a signal in, what is asked next out.
import assert from 'node:assert/strict';
import { beforeEach, test } from 'node:test';
import { createBoard, due } from '../src/board.mjs';

let state, board;
const card = () => state.cards.c1;
const about = (it = card()) => ({ id: it.id, turn: it.turn });
const press = (what, it = card()) => board(`${what} (${it.id}#${it.turn})`);
const built = (more = {}) => board({ card: about(), id: 'c1', branch: 'feat/factory-c1', commit: 'abc', costUsd: 1, verified: { passed: true, checks: ['it works'] }, ...more });
const reviewed = (findings = [], more = {}) => board({ card: about(), review: { findings, touched: ['errors'], unchecked: [], skipped: [], rest: [], usd: 0.5, ...more } });
const finding = (serious) => ({ door: 'errors', path: 'a.mjs', at: 3, text: 'catch {}', problem: 'It hides an error.', serious });

beforeEach(() => {
  state = { next: 1, cards: {}, ideas: {} };
  board = createBoard({ state, tries: 3, limit: 5, now: () => 1 });
  board({ add: { title: 'A card', text: 'Do it', checks: ['it works'] } });
});
const start = () => { board({ move: 'c1', do: 'ready' }); return board({ next: true }); };

test('a card is built, reviewed, approved and merged, each under its own key', () => {
  assert.deepEqual(start().to, ['bench']);
  const r = built();
  assert.deepEqual([r.to, r.replaces, r.payload.commit], [['review'], 'c1', 'abc']);
  assert.deepEqual(reviewed().to, ['approve']);
  assert.deepEqual(press('land').to, ['land']);
  assert.equal(board({ card: about(), commit: 'def' }), null);
  assert.deepEqual([card().column, card().commit], ['Done', 'def']);
});

test('one card at a time, the highest priority first, until it is merged or stuck', () => {
  board({ add: { title: 'Sooner', priority: 5 } });
  for (const id of ['c1', 'c2']) board({ move: id, do: 'ready' });
  board({ next: true });
  assert.equal(state.cards.c2.column, 'Building');
  assert.equal(board({ next: true }), null);
  board({ lost: about(state.cards.c2), code: 'timeout', neuron: 'build' });
  assert.equal(state.cards.c2.column, 'Stuck');
  assert.equal(due(state).id, 'c1');
});

test('a serious finding sends it back with the finding; a small one comes back as a card', () => {
  start(); built();
  const r = reviewed([finding(true)]);
  assert.deepEqual(r.to, ['bench']);
  assert.match(r.payload.findings[0], /a\.mjs:3 It hides an error/);
  built();
  assert.deepEqual(reviewed([finding(false)]).to, ['approve']);
  press('land'); board({ card: about(), commit: 'def' });
  assert.match(state.cards.c2.title, /Look at a\.mjs/);
  assert.equal(state.cards.c2.from, 'c1');
});

test('a card that is still not right after three builds asks a person', () => {
  start();
  for (let n = 0; n < 2; n++) assert.deepEqual(built({ verified: { passed: false, checks: ['no'] } }).to, ['bench']);
  assert.deepEqual(built({ verified: { passed: false, checks: ['no'] } }).to, ['help']);
  assert.equal(card().column, 'Stuck');
  assert.deepEqual(press('on').to, ['bench']);
});

test('a card at its spending limit asks a person, and what was spent is not forgotten', () => {
  start();
  assert.deepEqual(built({ costUsd: 5 }).to, ['help']);
  assert.match(card().why, /\$5\.00/);
  assert.deepEqual(card().asking.buttons.map(([id]) => id), ['more', 'drop']);
  assert.deepEqual(press('more').to, ['review']);
  assert.equal(card().limit, 10);
  board({ lost: about(), code: 'inner', neuron: 'review' });
  assert.equal(press('again').to[0], 'bench');
  assert.equal(card().past, 5);
});

test('a review nobody answered is not a pass', () => {
  start(); built();
  assert.deepEqual(reviewed([], { unchecked: ['errors'] }).to, ['help']);
});

test('a build is not cut: stopping it waits, and its result goes nowhere', () => {
  start();
  assert.equal(board({ move: 'c1', do: 'back' }), null);
  assert.equal(card().column, 'Building');
  assert.equal(built(), null);
  assert.equal(card().column, 'Backlog');
});

test('a review is cut at once, and what it says later is dropped', () => {
  start(); built();
  const late = about();
  assert.deepEqual(board({ move: 'c1', do: 'back' }).to, ['stop']);
  assert.equal(board({ card: late, review: { findings: [] } }), null);
  assert.equal(card().column, 'Backlog');
});

test('a button of an older question does nothing', () => {
  start(); built(); reviewed();
  const old = about();
  board({ move: 'c1', do: 'redo', note: 'Use fewer words' });
  assert.match(card().task.findings[0], /Use fewer words/);
  assert.equal(board(`land (${old.id}#${old.turn})`), null);
  assert.equal(card().column, 'Building');
});

test('a merge that was cut off is asked again once, then a person is', () => {
  start(); built(); reviewed(); press('land');
  assert.deepEqual(board({ lost: about(), code: 'unknown', neuron: 'land' }).to, ['land']);
  assert.deepEqual(board({ lost: about(), code: 'unknown', neuron: 'land' }).to, ['help']);
});

test('an unanswered question is asked again', () => {
  start(); built(); reviewed();
  const r = board({ lost: about(), code: 'timeout', neuron: 'approve' });
  assert.deepEqual(r.to, ['approve']);
  assert.equal(r.payload.options[0].text, `land (c1#${card().turn})`);
});

test('an idea may be answered with a question; the answer goes back to the planner', () => {
  assert.deepEqual(board({ idea: 'Something' }).to, ['plan']);
  const idea = state.ideas.i2;
  assert.deepEqual(board({ card: about(idea), question: 'Which?', options: ['This', 'That'], cards: [], usd: 0.1 }).to, ['help']);
  assert.deepEqual(press('option1', idea).payload.answers, [{ question: 'Which?', answer: 'That' }]);
  board({ card: about(idea), question: '', options: [], cards: [{ title: 'One' }, { title: 'Two' }], usd: 0.1 });
  assert.equal(idea.column, 'Planned');
  assert.ok(state.cards.c3.priority > state.cards.c4.priority);
});
