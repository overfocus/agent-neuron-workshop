// What this uses of the factory and the reviewer. `npm install` fetches both, each at the commit named in package.json.
// Nothing of theirs is copied or changed here.
import { fileURLToPath } from 'node:url';

const file = (name) => fileURLToPath(import.meta.resolve(name));
/** The factory's build: tests first, then the code, then a check. */
export const BUILD_NETWORK = file('agent-neuron-factory/factory/implement.network.json');
/** The reviewer that gives each risky part of a change its own question. */
export const REVIEW_NETWORK = file('agent-neuron-pr/network/pr.network.json');

export { serve } from 'agent-neuron-factory/factory/serve.mjs';
export { claude } from 'agent-neuron-factory/factory/claude.mjs';
export { git, install, lock, problemWith, run } from 'agent-neuron-factory/factory/lock.mjs';
export { project, testCommand } from 'agent-neuron-factory/factory/project.mjs';
export { labelled } from 'agent-neuron-factory/lib/watch.mjs';
export { change } from 'agent-neuron-pr/lib/change.mjs';
export { engine } from 'agent-neuron-pr/lib/review.mjs';
