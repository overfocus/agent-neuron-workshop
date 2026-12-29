// A made-up GitHub for the tests: a bare repository, a `gh` that writes down what it was asked, and an ssh that stays here.
import { execFileSync } from 'node:child_process';
import { chmodSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { delimiter, join } from 'node:path';

const PATH = process.env.PATH;
const GH = `#!${process.execPath}
const fs = require('node:fs'); const dir = __dirname + '/'; const a = process.argv.slice(2);
fs.appendFileSync(dir + 'asked.jsonl', JSON.stringify(a) + '\\n');
const read = (f) => JSON.parse(fs.readFileSync(dir + f, 'utf8'));
const out = (v) => console.log(typeof v === 'string' ? v : JSON.stringify(v));
const what = a.slice(0, 2).join(' ');
if (what === '--version') out('gh');
else if (what === 'auth status') process.exit(fs.existsSync(dir + 'signed') ? 0 : 1);
else if (what === 'api user') out({ login: 'you', id: 42 });
else if (what === 'repo view') out({ defaultBranchRef: { name: read('base.json') }, visibility: 'PUBLIC' });
else if (what === 'label create') { if (fs.existsSync(dir + 'label')) { console.error('label with name "workshop" already exists'); process.exit(1); } fs.writeFileSync(dir + 'label', ''); }
else if (what === 'repo create') {
  const git = (...x) => require('node:child_process').execFileSync('git', ['-C', a[a.indexOf('--source') + 1], ...x], { stdio: 'inherit' });
  git('remote', 'add', 'origin', 'git@github.com:you/' + a[2] + '.git'); git('push', '-q', '-u', 'origin', 'HEAD'); out('https://github.com/you/' + a[2]);
}
else if (what === 'api graphql') out({ data: { viewer: { login: 'you' }, repository: { found: { pageInfo: { hasNextPage: false }, nodes: a.some((x) => x.includes('pullRequests(')) ? [{ number: 9, title: 'A pull request', timelineItems: { nodes: [] } }] : read('issues.json') } } } });
else if (what === 'pr list') out(fs.existsSync(dir + 'pr') ? [{ number: 12, url: 'https://github.com/example/bill/pull/12', isCrossRepository: false }] : []);
else if (what === 'pr create') { fs.writeFileSync(dir + 'pr', ''); out('https://github.com/example/bill/pull/12'); }
else if (what === 'pr edit') out('');
else process.exit(1);
`;

export function hub(t, dir, { issues = [], base = 'main' } = {}) {
  const bare = join(dir, 'bare.git');
  const bin = join(dir, 'bin');
  mkdirSync(bin);
  execFileSync('git', ['init', '-q', '--bare', '-b', 'main', bare]);
  writeFileSync(join(dir, 'ssh'), `#!/bin/sh\nfor c; do :; done\nexec "\${c%% *}" '${bare}'\n`);
  writeFileSync(join(bin, 'gh'), GH);
  for (const f of [join(dir, 'ssh'), join(bin, 'gh')]) chmodSync(f, 0o755);
  Object.assign(process.env, { PATH: `${bin}${delimiter}${PATH}`, GIT_SSH_COMMAND: join(dir, 'ssh'), GIT_SSH_VARIANT: 'ssh' });
  t.after(() => { process.env.PATH = PATH; delete process.env.GIT_SSH_COMMAND; delete process.env.GIT_SSH_VARIANT; });
  const put = (f, v) => writeFileSync(join(bin, f), JSON.stringify(v));
  put('issues.json', issues);
  put('base.json', base);
  return {
    bin, put,
    sign: () => put('signed', true),
    there: (...a) => execFileSync('git', ['-C', bare, ...a], { encoding: 'utf8' }).trim(),
    asked: (what) => (existsSync(join(bin, 'asked.jsonl')) ? readFileSync(join(bin, 'asked.jsonl'), 'utf8').trim().split('\n').map((l) => JSON.parse(l)) : []).filter((a) => a.slice(0, 2).join(' ') === what),
  };
}
