// Who does which job. Each job has a model, and a cap in dollars from agents/caps.json. A project can choose others, while
// its workshop is open too: every call looks here first, so a choice counts from the next call on.
//
//   opus, sonnet, claude-…     a model of Claude Code, on your account
//   ollama:qwen3-coder         an agent and its model. `ollama` is built in: Claude Code's tools, with a model on this computer
//   mine:some-model            an agent of yours, from agents.json (see README, "Other models")
import { readFileSync, renameSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

export const AGENTS = join(homedir(), '.agent-neuron-workshop', 'agents.json');
const CAPS = JSON.parse(readFileSync(new URL('../agents/caps.json', import.meta.url), 'utf8'));
export const JOBS = Object.keys(CAPS);
const BUILT_IN = { ollama: { env: { ANTHROPIC_BASE_URL: 'http://127.0.0.1:11434', ANTHROPIC_AUTH_TOKEN: 'ollama', ANTHROPIC_API_KEY: '' }, free: true } };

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
  if (typeof who !== 'string' || !/^[\w][\w.:/@[\]-]{0,199}$/.test(who)) throw new Error('that is not the name of a model');
  const at = who.indexOf(':');
  if (at < 0) return { by: 'claude', model: who };
  const [by, model] = [who.slice(0, at), who.slice(at + 1)];
  const known = { ...BUILT_IN, ...read(file) };
  const a = Object.hasOwn(known, by) ? known[by] : undefined;
  if (!a) throw new Error(`there is no agent "${by}". There is: ${Object.keys(known).join(', ')}. Others go in ${file}`);
  if (!model) throw new Error(`say which model of ${by}, as in ${by}:some-model`);
  if (a.command && !(Array.isArray(a.command) && a.command.length && a.command.every((w) => typeof w === 'string'))) throw new Error(`"command" of ${by} in ${file} is not a list of words`);
  if (!a.command && !a.env) throw new Error(`${by} in ${file} needs "command" or "env"`);
  return { by, model, env: a.env, command: a.command, free: a.free === true };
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
