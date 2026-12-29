// The workshop on a project of yours. Each project has one folder of ours, found by where the project is: so the same
// command opens it the first time, and later goes on where it was closed.
import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { basename, join } from 'node:path';
import { spent } from './purse.mjs';
import { connect } from './github.mjs';
import { servePage } from './server.mjs';
import { git } from './siblings.mjs';
import { openWorkshop } from './workshop.mjs';

export const PROJECTS = join(homedir(), '.agent-neuron-workshop', 'projects');
const read = (file) => { try { return JSON.parse(readFileSync(file, 'utf8')); } catch { return undefined; } };
const write = (file, value) => { writeFileSync(`${file}.new`, JSON.stringify(value, null, 1), { mode: 0o600 }); renameSync(`${file}.new`, file); };
const alive = (pid) => { try { process.kill(pid, 0); return true; } catch (e) { return e.code === 'EPERM'; } };

/** Our folder for the project that `folder` is in. */
export function homeOf(folder, projects = PROJECTS) {
  let repo;
  try { repo = git(folder, 'rev-parse', '--show-toplevel'); } catch { throw new Error(`${folder} is not in a git repository`); }
  return { repo, home: join(projects, `${basename(repo)}-${createHash('sha256').update(repo).digest('hex').slice(0, 8)}`) };
}

/** Where a workshop is open, or undefined. After a crash the file is still there, and nobody is. */
export function openAt(home) {
  const o = read(join(home, 'open.json'));
  return o && alive(o.pid) ? o : undefined;
}

/**
 * @param {object} o
 * @param {string} o.folder    anywhere in a checkout of the project
 * @param {string[]} o.claude  see openWorkshop
 * @param {number} [o.dollars] what the agents may spend from now until it is closed; without it they are not asked
 * @param {string} [o.branch]  the project branch, chosen the first time
 * @param {boolean} [o.github] take issues in and let a person publish (github.mjs); remembered, and false forgets it
 * @param {string} [o.projects] where our folders are
 * @param {string} [o.agents]  see openWorkshop
 */
export async function openProject({ folder, claude, dollars = 0, branch, github, projects = PROJECTS, agents }) {
  const { repo, home } = homeOf(folder, projects);
  try { git(repo, 'rev-parse', '--verify', '-q', 'HEAD'); } catch { throw new Error(`${repo} has no commit yet: the workshop starts from one`); }
  mkdirSync(home, { recursive: true, mode: 0o700 });

  const known = read(join(home, 'project.json'));
  if (known && branch && branch !== known.branch) throw new Error(`this project's cards go into "${known.branch}": that was chosen the first time`);
  branch = known?.branch ?? branch ?? 'workshop';

  github ??= known?.github ?? false;

  // `open.json` says where an open workshop is, for a program that wants to use it. It holds the page's token.
  const open = join(home, 'open.json');
  const other = openAt(home);
  if (other) throw new Error(`it is open already: ${other.url}`);
  const w = await openWorkshop({ repo, home, branch, claude, total: spent(home) + dollars, agents });
  let page;
  try {
    if (github) w.github = await connect({ repo: w.repo, home, branch, cards: () => Object.values(w.state().cards), add: w.add }).catch((e) => { throw new Error(`${e.message}. To open it without GitHub, add --no-github`); });
    page = await servePage(w, { note: dollars ? '' : 'Look only: no money was given, so no agent is asked.' });
    write(join(home, 'project.json'), { repo, branch, github });
    write(open, { pid: process.pid, url: page.url, repo });
  } catch (e) {
    page?.close();
    w.github?.close();
    await w.close();
    throw e;
  }
  w.closed.then(() => { page.close(); w.github?.close(); rmSync(open, { force: true }); });
  return { w, page, home, again: Boolean(known) };
}
