// What this uses of the repos checked out beside it. Nothing of theirs is copied or changed.
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const BESIDE = resolve(dirname(fileURLToPath(import.meta.url)), '..', '..');
/** The factory's build: tests first, then the code, then a check. */
export const BUILD_NETWORK = join(BESIDE, 'agent-neuron-factory/factory/implement.network.json');
/** The reviewer that gives each risky part of a change its own question. */
export const REVIEW_NETWORK = join(BESIDE, 'agent-neuron-pr/network/pr.network.json');

export { serve } from '../../agent-neuron-factory/factory/serve.mjs';
export { claude } from '../../agent-neuron-factory/factory/claude.mjs';
export { git, install, lock, problemWith, run } from '../../agent-neuron-factory/factory/lock.mjs';
export { change } from '../../agent-neuron-pr/lib/change.mjs';
export { engine } from '../../agent-neuron-pr/lib/review.mjs';
