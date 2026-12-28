// The observer. A neuron that fails tells no other neuron, so this reads the live stream: `lost` is called for a call
// that went wrong, and the workshop hands that to the board.
const WORK = { bench: 'Building', build: 'Building', review: 'Review', land: 'Landing', plan: 'Planning' };

/**
 * @param {object} o
 * @param {() => {cards: object, ideas: object}} o.state
 * @param {(about: {id: string, turn: number}, code: string, neuron: string, message?: string) => void} o.lost
 */
export function createWatch({ state, lost }) {
  const asked = new Map(); // the id of a question's signal -> what it is about
  const cardOf = (e) => (e.payload?.type === 'json' ? e.payload.data?.card : undefined);
  /** A task can be too long for the stream to show whole. One is worked on at a time, so its column names it. */
  const working = (neuron) => Object.values({ ...state().cards, ...state().ideas }).find((c) => c.column === WORK[neuron]);
  const why = {}; // what last failed inside a network: out here the engine says only that something did
  const seen = (e) => {
    const at = e.neuron ?? e.from;
    if (e.type === 'signal' && e.from === 'board' && cardOf(e)) asked.set(e.id, cardOf(e));
    const about = cardOf(e) ?? asked.get(e.replyTo) ?? working(at);
    if (!about) return;
    if (e.type === 'error' || e.type === 'unknown') lost(about, e.code, at, e.code === 'inner' && why[at] ? why[at] : e.message);
    if (e.type === 'drop' && (e.reason === 'hops' || e.reason === 'expired')) lost(about, e.reason, at);
    if (e.type === 'quiet' && at !== 'board' && at !== 'stop') lost(about, 'quiet', at);
  };
  seen.inside = (e) => { if (e.type === 'error' || e.type === 'unknown') why[e.instance] = `${e.neuron}: ${e.message}`; };
  return seen;
}
