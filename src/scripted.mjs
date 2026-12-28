// A made-up project and a folder with the scripted `claude`, for the demo and the tests.
import { chmodSync, cpSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { git } from './siblings.mjs';

const at = (p) => fileURLToPath(new URL(p, import.meta.url));
const quote = (s) => `'${s.replaceAll("'", `'\\''`)}'`;

/** @param {string} dir an empty folder @param {number} pace how slow the agents are, 1 being for people to watch */
export function scripted(dir, pace = 1) {
  const repo = join(dir, 'project');
  cpSync(at('../demo/project'), repo, { recursive: true });
  git(dir, 'init', '-q', '-b', 'main', repo);
  git(repo, 'config', 'user.name', 'Example');
  git(repo, 'config', 'user.email', 'example@example.com');
  git(repo, 'config', 'commit.gpgsign', 'false');
  git(repo, 'add', '-A');
  git(repo, 'commit', '-q', '-m', 'What a meal costs');
  const agents = join(dir, 'agents');
  mkdirSync(agents);
  writeFileSync(join(agents, 'claude'), `#!/bin/sh\nWORKSHOP_PACE=${Number(pace)} exec ${quote(process.execPath)} ${quote(at('../agents/claude.mjs'))} "$@"\n`);
  chmodSync(join(agents, 'claude'), 0o755);
  return { repo, agents, home: join(dir, 'home') };
}
export async function until(ok, ms = 60_000) {
  for (const end = Date.now() + ms; Date.now() < end; await new Promise((r) => setTimeout(r, 60))) { const v = await ok(); if (v) return v; }
  return undefined;
}
