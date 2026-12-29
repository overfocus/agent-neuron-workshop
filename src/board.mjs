// The rules of the workshop: what the board does with each signal. It answers with the next thing to ask, or with nothing.
//
//   - Every question about a card goes out under the card's id as its key, so a newer one ends a review or a question that
//     is still open. A build and a merge are effects: they are never cut, so a wish to stop one waits until it is over.
//   - A card has a `turn`, one more each time it is sent anywhere. An answer about an older turn is late, and is dropped.
//   - One card at a time, from its build until it is merged or stuck. So each card starts from what the last one left.
import { LEAST } from './purse.mjs';

const BUSY = ['Building', 'Review', 'Approve', 'Landing'];
const MAX_CARDS = 8;
const MAX_QUESTIONS = 3;

const line = (s, n = 200) => String(s ?? '').trim().slice(0, n);
const lines = (a, n = 12) => (Array.isArray(a) ? a : []).map((x) => line(x, 400)).filter(Boolean).slice(0, n);
const dollars = (n) => `$${n.toFixed(2)}`;

/** The next card to start, or nothing: none is ready, or one is still being worked on. */
export function due({ cards }) {
  const all = Object.values(cards);
  if (all.some((c) => BUSY.includes(c.column))) return undefined;
  return all.filter((c) => c.column === 'Ready').sort((a, b) => b.priority - a.priority || a.since - b.since)[0];
}
export const underWay = ({ cards, ideas }) => [...Object.values(cards).filter((c) => [...BUSY, 'Stuck'].includes(c.column)), ...Object.values(ideas).filter((i) => ['Planning', 'Asking'].includes(i.column))];

/**
 * @param {object} o
 * @param {{next: number, cards: object, ideas: object}} o.state  changed in place
 * @param {number} o.tries  builds a card may have before it asks you
 * @param {number} o.limit  dollars a card may cost before it asks you
 * @param {(id: string) => number} o.spent  dollars a card has cost so far (purse.mjs)
 * @param {() => number} o.now
 * @returns {(payload: any) => object | null}
 */
export function createBoard({ state, tries, limit, spent, now }) {
  const { cards, ideas } = state;
  const cost = (c) => spent(c.id);
  const over = (c) => c.limit - cost(c) < LEAST;
  const find = (id) => cards[id] ?? ideas[id];

  function add({ title, text, checks, priority, issue }, from) {
    // An issue is one card for good, also when that was dropped.
    if (issue && Object.values(cards).some((c) => c.issue === issue)) return;
    const id = `c${state.next++}`;
    cards[id] = { id, title: line(title, 120) || 'Untitled', text: line(text, 4000), checks: lines(checks), priority: Number(priority) || 0, from, column: 'Backlog', turn: 0, tries: 0, limit, since: now(), why: '', ...(issue && { issue }) };
  }

  function send(it, column, to, payload, why = '') {
    Object.assign(it, { column, why, turn: it.turn + 1, since: now() });
    return { payload: { ...payload, card: { id: it.id, turn: it.turn } }, to: [to], replaces: it.id };
  }
  function ask(it, column, who, why, notes, buttons) {
    it.asking = { column, who, why, notes, buttons };
    return send(it, column, who, {
      title: `${it.title} (${it.id})`,
      notes: [why, ...notes].filter(Boolean),
      options: buttons.map(([id, label]) => ({ id, label, text: `${id} (${it.id}#${it.turn + 1})` })),
    }, why);
  }
  const askAgain = (it) => ask(it, it.asking.column, it.asking.who, it.asking.why, it.asking.notes, it.asking.buttons);
  const rest = (c, column, why = '') => { Object.assign(c, { column, why, turn: c.turn + 1, since: now(), wish: undefined }); return null; };
  /** Leave the work: whatever is open under the card's key ends. */
  const leave = (c, column) => send(c, column, 'stop', {});

  /** The factory stopped at the tests because it could not lock them. They may be there all the same. */
  const unlocked = (t) => Boolean(t?.stopped && t.worktree && !t.tests && /^the tests could not be locked/.test(t.why));

  function stuck(c, why, notes = []) {
    return ask(c, 'Stuck', 'help', why, notes, [
      ...(over(c) ? [['more', `Let it cost ${dollars(limit)} more`]] : []),
      ...(!over(c) && c.task && !c.task.stopped ? [['on', c.at === 'review' ? 'Review it again' : 'Go on with it']] : []),
      ...(!over(c) && unlocked(c.task) ? [['keep', 'Keep its tests and write the code']] : []),
      ...(over(c) ? [] : [['again', 'Start it again from nothing']]),
      ['drop', 'Drop the card'],
    ]);
  }

  function build(c) {
    c.at = 'build';
    if (over(c)) return stuck(c, `It has cost ${dollars(cost(c))}, and its limit is ${dollars(c.limit)}.`);
    if (c.tries >= tries) return stuck(c, `It was built ${c.tries} times and is still not right.`, c.task?.findings);
    c.tries += 1;
    return send(c, 'Building', 'bench', c.task ?? {
      id: c.id, risk: 'normal', route: [], log: [], sessions: {}, totals: {},
      ask: `${c.title}\n\n${c.text}`, spec: { text: c.text || c.title, checks: c.checks },
    }, c.why);
  }
  function fresh(c) {
    Object.assign(c, { why: c.task ? 'Started again from nothing.' : '', task: undefined, review: undefined, tries: 0 });
    return build(c);
  }
  function review(c) {
    c.at = 'review';
    if (over(c)) return stuck(c, `It has cost ${dollars(cost(c))}, and its limit is ${dollars(c.limit)}.`);
    return send(c, 'Review', 'review', { branch: c.task.branch, commit: c.task.commit });
  }
  function redo(c, findings, why) {
    c.task = { ...c.task, findings };
    c.why = why;
    return build(c);
  }

  const says = (f) => `${f.path}:${f.at} ${f.problem} [${f.door}]`;
  function built(c, { card, ...task }) {
    c.task = task;
    if (c.wish) return rest(c, c.wish);
    if (task.stopped) return stuck(c, line(task.why ?? 'The build stopped.', 600));
    if (!task.verified?.passed) {
      const why = lines(task.verified?.checks);
      return redo(c, why.length ? why : ['The check did not pass.'], 'The check did not pass, so it was sent back.');
    }
    return review(c);
  }
  function reviewed(c, r) {
    c.review = r;
    if (r.touched.length && r.unchecked.length && r.touched.every((d) => r.unchecked.includes(d) || r.skipped.includes(d))) return stuck(c, 'No reviewer gave an answer, so it was not reviewed.');
    const open = r.findings.filter((f) => f.stands !== false);
    const serious = open.filter((f) => f.serious);
    if (serious.length) return redo(c, serious.map(says), `The reviewer sent it back: ${says(serious[0])}`);
    return ask(c, 'Approve', 'approve', 'May this be merged into the project branch?', [
      ...(c.task.verified.checks ?? []).map((x) => `Checked: ${x}`),
      ...open.map((f) => `Noted by a reviewer: ${says(f)}`),
      ...(r.unchecked.length ? [`NOT CHECKED, the reviewer failed: ${r.unchecked.join(', ')}`] : []),
      ...(r.rest.length ? [`No reviewer looked at: ${r.rest.map((x) => x.path).join(', ')}`] : []),
      `It cost ${dollars(cost(c))}.`,
    ], [['land', 'Merge it'], ['drop', 'Drop the card']]);
  }
  function landed(c, p) {
    if (p.clash) return stuck(c, p.clash);
    c.commit = p.commit;
    // What a reviewer noted and nobody had to mend comes back as a card of its own.
    for (const f of (c.review?.findings ?? []).filter((x) => x.stands !== false && !x.serious)) add({ title: `Look at ${f.path}: ${line(f.problem, 80)}`, text: `${says(f)}\n\nThe line: ${f.text}` }, c.id);
    return rest(c, 'Done');
  }

  function plan(i) {
    return send(i, 'Planning', 'plan', { idea: i.title, answers: i.answers });
  }
  function planned(i, p) {
    if (p.question && i.answers.length < MAX_QUESTIONS) {
      i.question = line(p.question, 400);
      i.options = lines(p.options, 4);
      return ask(i, 'Asking', 'help', i.question, [], [...i.options.map((o, n) => [`option${n}`, o]), ['drop', 'Drop the idea']]);
    }
    const made = (p.cards ?? []).slice(0, MAX_CARDS);
    if (!made.length) return ask(i, 'Asking', 'help', 'The planner made no cards.', [], [['again', 'Ask it again'], ['drop', 'Drop the idea']]);
    made.forEach((c, n) => add({ ...c, priority: made.length - n }, i.id));
    return rest(i, 'Planned', `${made.length} card${made.length === 1 ? '' : 's'}`);
  }

  /** One of your buttons. */
  function said(it, what) {
    if (what === 'drop') return rest(it, 'Dropped');
    if (ideas[it.id]) {
      const answer = it.options?.[Number(/^option(\d+)$/.exec(what)?.[1])];
      if (answer) it.answers.push({ question: it.question, answer });
      return plan(it);
    }
    if (what === 'land') return send(it, 'Landing', 'land', { task: it.task, title: it.title });
    if (what === 'more') it.limit += limit;
    it.tries = 0;
    if (what === 'again') return fresh(it);
    if (what === 'keep' && unlocked(it.task)) {
      const { stopped, why, ...task } = it.task;
      it.task = { ...task, keep: true };
      it.why = '';
      return build(it);
    }
    if (it.at === 'review') return review(it);
    return it.task?.stopped ? fresh(it) : build(it);
  }

  function lost(it, { code, neuron, message }) {
    const why = code === 'closed' ? 'The workshop was closed while this was under way.' : `The step "${neuron}" did not finish: ${line(message, 400) || code}`;
    if (['Approve', 'Stuck', 'Asking'].includes(it.column)) {
      if (code !== 'quiet') return it.column === 'Stuck' ? stuck(it, it.asking.why, it.asking.notes) : askAgain(it);
      return it.column === 'Approve' ? stuck(it, 'You closed the question without an answer.') : rest(it, ideas[it.id] ? 'Dropped' : 'Backlog', 'You closed the question without an answer.');
    }
    if (ideas[it.id]) return ask(it, 'Asking', 'help', why, [], [['again', 'Ask the planner again'], ['drop', 'Drop the idea']]);
    if (it.wish) return rest(it, it.wish);
    // Merging looks first whether it is merged already, so it can be asked again.
    if (it.column === 'Landing' && !it.relanded) { it.relanded = true; return send(it, 'Landing', 'land', { task: it.task, title: it.title }); }
    return stuck(it, why);
  }

  function moved(c, { do: what, priority, note }) {
    const { column } = c;
    if (what === 'priority' && ['Backlog', 'Ready'].includes(column)) c.priority = Number(priority) || 0;
    else if (what === 'ready' && ['Backlog', 'Dropped'].includes(column)) return rest(c, 'Ready');
    else if (what === 'back' || what === 'drop') {
      const to = what === 'drop' ? 'Dropped' : 'Backlog';
      if (column === 'Building') c.wish = to;
      else if (['Review', 'Approve', 'Stuck'].includes(column)) return leave(c, to);
      else if (['Backlog', 'Ready'].includes(column)) return rest(c, to);
    } else if (what === 'redo' && line(note) && c.task && !c.task.stopped && ['Approve', 'Stuck'].includes(column)) {
      c.tries = 0;
      return redo(c, [`The person who approves says: ${line(note, 2000)}`], `You sent it back: ${line(note)}`);
    }
    return null;
  }
  function edited(e) {
    const c = cards[e.id];
    if (c && ['Backlog', 'Ready'].includes(c.column)) Object.assign(c, { title: line(e.title, 120) || c.title, text: line(e.text, 4000), checks: lines(e.checks) });
    return null;
  }

  return (p) => {
    if (p?.idea && !p.card) {
      const id = `i${state.next++}`;
      ideas[id] = { id, title: line(p.idea, 4000), answers: [], column: 'Planning', turn: 0 };
      return plan(ideas[id]);
    }
    if (p?.add) { add(p.add, p.add.issue ? `#${p.add.issue}` : 'you'); return null; }
    if (p?.edit) return edited(p.edit);
    if (p?.move) return cards[p.move] ? moved(cards[p.move], p) : null;
    if (p?.next) {
      const c = due(state);
      return c ? fresh(c) : null;
    }
    const button = typeof p === 'string' ? /^(\w+) \(([ci]\d+)#(\d+)\)$/.exec(p) : null;
    const about = button ? { id: button[2], turn: Number(button[3]) } : (p?.lost ?? p?.card);
    const it = about && find(about.id);
    if (!it || about.turn !== it.turn) return null; // late: it has moved on
    if (button) return said(it, button[1]);
    if (p.lost) return lost(it, p);
    if (it.column === 'Planning') return planned(it, p);
    if (it.column === 'Building') return built(it, p);
    if (it.column === 'Review') return reviewed(it, p.review);
    if (it.column === 'Landing') return landed(it, p);
    return null;
  };
}
