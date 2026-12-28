// Who does which job. Each job has a model, and a cap in dollars from agents/caps.json. A project can choose others, while
// its workshop is open too: every call looks here first, so a choice counts from the next call on.
//
//   opus, sonnet, claude-…     a model of Claude Code, on your account (claude:… if its name has a colon in it)
//   ollama:qwen3-coder         an agent and its model. `ollama` is built in: Claude Code's tools, with a model on this computer
//   mine:some-model            an agent of yours, from agents.json (see README, "Other models")
import { readFileSync, renameSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

export const AGENTS = join(homedir(), '.agent-neuron-workshop', 'agents.json');
const CAPS = JSON.parse(readFileSync(new URL('../agents/caps.json', import.meta.url), 'utf8'));
export const JOBS = Object.keys(CAPS);
const local = (port, key, more) => ({ env: { ANTHROPIC_BASE_URL: `http://127.0.0.1:${port}`, ANTHROPIC_AUTH_TOKEN: key, ANTHROPIC_API_KEY: '', ...more }, free: true });
/** Claude Code with another service behind it, as each of them documents it. */
const BUILT_IN = {
  claude: { env: {} },
  ollama: local(11434, 'ollama'),
  lmstudio: local(1234, 'lmstudio', { CLAUDE_CODE_ATTRIBUTION_HEADER: '0' }),
  openrouter: { env: { ANTHROPIC_BASE_URL: 'https://openrouter.ai/api', ANTHROPIC_API_KEY: '' }, needsKey: true },
};

function read(file) {
  let text;
  try { text = readFileSync(file, 'utf8'); } catch (e) { if (e.code === 'ENOENT') return {}; throw e; }
  try { return JSON.parse(text); } catch (e) { throw new Error(`${file} is not JSON: ${e.message}`); }
}

/**
 * What a name such as "ollama:qwen3" stands for.
 * @returns {{by: string, model: string, env?: Record<string, string>, command?: string[], free?: boolean}}
 */
export function agent(who, file = AGENTS) {
  if (typeof who !== 'string' || !/^[^\s\p{C}-][^\s\p{C}]{0,199}$/u.test(who)) throw new Error('that is not the name of a model');
  const at = who.indexOf(':');
  if (at < 0) return { by: 'claude', model: who };
  const [by, model] = [who.slice(0, at), who.slice(at + 1)];
  const theirs = read(file);
  const known = { ...BUILT_IN, ...theirs };
  // One that is built in needs only what is missing, such as a key.
  const a = Object.hasOwn(known, by) ? { ...(Object.hasOwn(BUILT_IN, by) && BUILT_IN[by]), ...known[by] } : undefined;
  if (!a) throw new Error(`there is no agent "${by}". There is: ${Object.keys(known).join(', ')}. Others go in ${file}`);
  if (!model) throw new Error(`say which model of ${by}, as in ${by}:some-model`);
  if (a.command && !(Array.isArray(a.command) && a.command.length && a.command.every((w) => typeof w === 'string'))) throw new Error(`"command" of ${by} in ${file} is not a list of words`);
  if (!a.command && !a.env) throw new Error(`${by} in ${file} needs "command" or "env"`);
  if (a.needsKey && !a.key && !a.env.ANTHROPIC_AUTH_TOKEN) throw new Error(`${by} needs a key. Put {"${by}": {"key": "…"}} in ${file}`);
  return { by, model, env: a.key ? { ...a.env, ANTHROPIC_AUTH_TOKEN: a.key } : a.env, command: a.command, free: a.free === true };
}

/**
 * Names to choose from. Any other is as good: this only saves typing. An agent of yours can list some, as "models", and
 * what Ollama and LM Studio have on this computer is asked of them.
 */
export async function offers(file = AGENTS, ports = { ollama: 11434, lmstudio: 1234 }) {
  let theirs = {};
  try { theirs = read(file); } catch { /* said when one of them is chosen */ }
  const ask = async (by, path, names) => {
    try { return names(await (await fetch(`http://127.0.0.1:${ports[by]}${path}`, { signal: AbortSignal.timeout(1000) })).json()).map((m) => `${by}:${m}`); } catch { return []; } // it does not run
  };
  const here = await Promise.all([ask('ollama', '/api/tags', (r) => r.models.map((m) => m.name)), ask('lmstudio', '/v1/models', (r) => r.data.map((m) => m.id))]);
  const own = Object.entries(theirs).flatMap(([by, a]) => (Array.isArray(a?.models) ? a.models : []).map((m) => `${by}:${m}`));
  return ['haiku', 'sonnet', 'opus', ...own, ...here.flat()].filter((w) => { try { return Boolean(agent(w, file)); } catch { return false; } });
}

/** Who does each job in this project, and the cap of one call. */
export function models(home) {
  const own = read(join(home, 'models.json'));
  return Object.fromEntries(JOBS.map((j) => [j, { who: own[j] ?? CAPS[j].model, usd: CAPS[j].usd }]));
}

/** Gives a job to another model; without a name, back to the one it came with. */
export function choose(home, job, who, file = AGENTS) {
  if (!JOBS.includes(job)) throw new Error(`there is no job "${job}". There is: ${JOBS.join(', ')}`);
  const path = join(home, 'models.json');
  const own = read(path);
  if (who) { agent(who, file); own[job] = who; } else delete own[job];
  writeFileSync(`${path}.new`, `${JSON.stringify(own, null, 1)}\n`);
  renameSync(`${path}.new`, path);
}
