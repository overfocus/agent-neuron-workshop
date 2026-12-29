// `neuron-workshop start`: from a folder to an open workshop, by questions, for someone who may never have used git. What is
// there already is not asked again, so it can be stopped anywhere and run again.
//
//   - Nothing is saved, written or sent before a yes to a question that says what.
//   - What looks like a secret is held back from the first version, and looked for once more before anything goes to GitHub.
//   - GitHub is optional, and private unless you say public. It signs you in with `gh auth login`, which it does not read.
import { spawnSync } from 'node:child_process';
import { appendFileSync, existsSync, lstatSync, mkdirSync, readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import { LABEL, slugOf } from './github.mjs';
import { project, testCommand } from './siblings.mjs';

const SECRET_NAME = /(^|\/)(\.env(\.[^/]+)?|[^/]+\.(pem|key|p12|pfx|jks|keystore)|id_(rsa|dsa|ecdsa|ed25519)|\.npmrc|\.netrc|\.pypirc|credentials(\.json)?|secrets?\.(json|ya?ml|toml)|service-account[^/]*\.json)$/i;
const EXAMPLE = /\.(example|sample|template|dist)$/i;
const SECRET_TEXT = /-----BEGIN [A-Z ]*PRIVATE KEY-----|\bAKIA[0-9A-Z]{16}\b|\bgh[pousr]_[A-Za-z0-9]{36}|\bgithub_pat_\w{40,}|\bsk-(ant|proj)-[\w-]{20,}|\bxox[abprs]-[\w-]{10,}|\bAIza[\w-]{35}/;
const BIG = 50 * 1024 * 1024;

/** Why a file should not be saved in the project's history, or ''. */
export function holdBack(repo, file) {
  if (file.endsWith('/')) return 'a project of its own';
  if (SECRET_NAME.test(file) && !EXAMPLE.test(file)) return 'looks like a secret';
  let s;
  try { s = lstatSync(join(repo, file)); } catch { return ''; }
  if (!s.isFile()) return '';
  if (s.size > BIG) return 'too big for GitHub';
  return s.size < 1 << 20 && SECRET_TEXT.test(readFileSync(join(repo, file), 'latin1')) ? 'has a key in it' : '';
}

/** How a project that is not npm is most likely tested, by what lies in it. */
export function guess(repo) {
  const has = (f) => existsSync(join(repo, f));
  if (has('Cargo.toml')) return { test: 'cargo test', run: ['cargo'] };
  if (has('go.mod')) return { test: 'go test ./...', run: ['go'] };
  if (has('Makefile') && /^test\s*:/m.test(readFileSync(join(repo, 'Makefile'), 'utf8'))) return { test: 'make test', run: ['make'], locked: ['Makefile'] };
  if (has('pyproject.toml') || has('pytest.ini')) return { test: 'python3 -m pytest', run: ['python3'] };
  return undefined;
}
const IGNORE = `.DS_Store\n.env\n.env.*\n!.env.example\nnode_modules/\ntarget/\nbuild/\n__pycache__/\n`;

/**
 * @param {object} o
 * @param {string} o.folder
 * @param {(question: string, or?: string) => Promise<string>} o.ask  `or` is what Enter means
 * @param {(line: string) => void} o.say
 * @param {(bin: string, ...args: string[]) => boolean} o.hand  runs a program that talks to the person itself
 * @returns {Promise<{ repo: string, dollars: number, github: boolean } | undefined>} how to open it, or undefined: it was stopped
 */
export async function start({ folder, ask, say, hand }) {
  const run = (bin, args, { cwd, input } = {}) => spawnSync(bin, args, { cwd, input, encoding: 'utf8', env: { ...process.env, GIT_TERMINAL_PROMPT: '0', GH_PROMPT_DISABLED: '1' }, maxBuffer: 1 << 26 });
  const yes = async (q, or = 'y') => /^y/i.test(await ask(`${q} (y/n)`, or));
  const stopped = (why) => { say(why); return undefined; };

  if (run('git', ['--version']).status !== 0) return stopped(`git is not installed. ${process.platform === 'darwin' ? 'Run `xcode-select --install`' : 'Get it from https://git-scm.com'}, then start again.`);
  let dir = resolve(folder);
  if (!existsSync(dir)) {
    if (!await yes(`There is no folder ${dir}. Make it?`)) return stopped('Nothing was done.');
    mkdirSync(dir, { recursive: true });
  }
  dir = realpathSync(dir);
  const git = (...args) => {
    const r = run('git', ['-C', dir, ...args]);
    if (r.status !== 0) throw new Error(`git ${args[0]}: ${(r.stderr || r.error?.message || '').trim()}`);
    return r.stdout.trim();
  };
  const tried = (...args) => { try { return git(...args); } catch { return ''; } };
  const gh = (...args) => run('gh', args, { cwd: dir });

  // 1. A history of its own.
  const top = tried('rev-parse', '--show-toplevel');
  if (top) {
    if (top !== dir) say(`${dir} is part of the project ${top}, so that is what the workshop works on.`);
    dir = top;
  } else {
    const home = realpathSync(homedir());
    if (dir === home || `${home}/`.startsWith(dir === '/' ? '/' : `${dir}/`)) return stopped(`${dir} holds more than one project. Make a folder for this one, and start there.`);
    say('The workshop works on a saved history of your project, so that you can always go back. That is kept with git, in this folder.');
    if (!await yes(`Keep a history of ${dir}?`)) return stopped('Nothing was done.');
    git('init', '-q', '-b', 'main');
  }
  const saved = () => Boolean(tried('rev-parse', '--verify', '-q', 'HEAD'));

  // 2. GitHub: asked first, because it knows an address for the history that is not your own.
  const origin = tried('remote', 'get-url', 'origin');
  let slug = slugOf(origin);
  let signed = gh('auth', 'status').status === 0;
  let github = Boolean(slug);
  if (origin && !slug) say('Your project is kept somewhere other than GitHub, so issues and publishing are left out.');
  else if (!slug) github = await yes('Do you want it on GitHub too, for issues and to publish? You can do that later', 'n');
  if (github && !signed) {
    if (gh('--version').status !== 0) {
      say(`That needs GitHub's own program, gh: ${process.platform === 'darwin' ? '`brew install gh`, or ' : ''}https://cli.github.com. Going on without GitHub: run this again when you have it.`);
    } else if (await yes('You are not signed in to GitHub here. Sign in now?')) signed = hand('gh', 'auth', 'login', '--hostname', 'github.com') && gh('auth', 'status').status === 0;
    if (!signed) { github = false; say('Going on without GitHub for now.'); }
  }

  // 3. The name on what is saved.
  if (!tried('config', 'user.name') || !tried('config', 'user.email')) {
    let me = {};
    if (signed) try { me = JSON.parse(gh('api', 'user').stdout); } catch { /* asked instead */ }
    say('Everything that is saved carries a name and an e-mail address. Whoever can see the project can see both.');
    if (!tried('config', 'user.name')) {
      const name = await ask('Your name, or any name', me.login);
      if (!name) return stopped('It needs a name. Start again when you have one.');
      git('config', 'user.name', name);
    }
    if (!tried('config', 'user.email')) {
      const hidden = me.id && me.login ? `${me.id}+${me.login}@users.noreply.github.com` : undefined;
      const email = await ask(hidden ? 'Your address. Press Enter for one from GitHub that hides yours' : 'Your address', hidden);
      if (!/^\S+@\S+$/.test(email)) return stopped('That is not an e-mail address. Start again when you have one.');
      git('config', 'user.email', email);
    }
  }

  // 4. How it is tested. Written before the first version, so that it is in it.
  let own;
  const has = (f) => existsSync(join(dir, f));
  if (!has('factory.json') && !has('package.json')) {
    const likely = guess(dir);
    const test = await ask(likely ? 'What runs your tests?' : 'What runs your tests? For example `make test`. Leave it empty for JavaScript, or if you do not know yet', likely?.test);
    if (test) {
      own = JSON.stringify(likely?.test === test ? likely : { test, run: [test.split(/\s+/)[0]] }, null, 2);
      // Read as the workshop will read it, before it is written.
      const blob = run('git', ['-C', dir, 'hash-object', '-w', '--stdin'], { input: `${own}\n` }).stdout.trim();
      const tree = run('git', ['-C', dir, 'mktree'], { input: `100644 blob ${blob}\tfactory.json\n` }).stdout.trim();
      try { project(dir, tree); } catch (e) { return stopped(`${e.message}\nPut it in a script, and name the script. Then start again.`); }
      say(`This goes into factory.json, which says what agents may run here:\n${own}`);
      if (!await yes('Is that right?')) return stopped('Then write factory.json yourself, as docs/LANGUAGES.md says, and start again.');
      writeFileSync(join(dir, 'factory.json'), `${own}\n`);
    }
  }

  // 5. The first version.
  if (!saved()) {
    if (!has('.gitignore')) writeFileSync(join(dir, '.gitignore'), IGNORE);
    const list = () => [...new Set(git('ls-files', '-co', '--exclude-standard', '-z').split('\0').filter(Boolean))];
    const held = list().map((f) => [f, holdBack(dir, f)]).filter(([, why]) => why);
    if (held.length) {
      say(`Held back, and written into .gitignore:\n${held.map(([f, why]) => `  ${f}  ${why}`).join('\n')}`);
      const text = readFileSync(join(dir, '.gitignore'), 'utf8');
      appendFileSync(join(dir, '.gitignore'), `${text && !text.endsWith('\n') ? '\n' : ''}${held.map(([f]) => `/${f.replace(/[\\*?[\]!# ]/g, '\\$&')}\n`).join('')}`);
      for (const [f] of held) if (tried('ls-files', '--', f)) git('rm', '-rqf', '--cached', '--', f); // out of the list to save; the file stays
    }
    const files = list();
    const left = files.filter((f) => holdBack(dir, f));
    if (left.length) return stopped(`Nothing was saved: ${left.join(', ')} could not be held back. Move it out of the folder, then start again.`);
    say(`The first version has ${files.length} file${files.length === 1 ? '' : 's'}:\n${files.slice(0, 20).map((f) => `  ${f}`).join('\n')}${files.length > 20 ? `\n  and ${files.length - 20} more` : ''}`);
    if (!await yes('Save it?')) return stopped('Nothing was saved. Change what you like, then start again.');
    git('add', '-A');
    git('commit', '-q', '-m', 'First version');
  } else {
    if (tried('status', '--porcelain', '--', 'factory.json')) {
      if (await yes('Save factory.json in the history? The workshop reads it from there')) {
        git('add', '--', 'factory.json');
        git('commit', '-q', '-m', 'How the project is tested', '--only', '--', 'factory.json');
      }
    }
    const loose = tried('status', '--porcelain').split('\n').filter(Boolean).length;
    if (loose) say(`${loose} change${loose === 1 ? ' is' : 's are'} not saved in the history yet. The workshop only sees what is.`);
  }
  const own2 = testCommand(dir);
  say(own2 ? `Tests run with \`${own2.join(' ')}\`.` : 'It does not say how it is tested, so agents take it for JavaScript, and a merge is only tested with the new tests.');
  if (own2 && project(dir) && tried('rev-parse', '--verify', '-q', 'refs/heads/workshop') && !project(dir, 'refs/heads/workshop')) say('Your cards go into the branch "workshop", which does not have factory.json yet: merge it there first.');

  // 6. On GitHub.
  if (github) github = await onGitHub();
  async function onGitHub() {
    const branch = tried('symbolic-ref', '--short', 'HEAD');
    const empty = slug && !JSON.parse(gh('repo', 'view', slug, '--json', 'defaultBranchRef').stdout || '{"defaultBranchRef":{"name":"?"}}').defaultBranchRef?.name;
    if (!slug || empty) {
      if (!branch || branch === 'workshop') { say('Switch to your main branch first, then start again for GitHub.'); return false; }
      const risky = git('ls-files', '-z').split('\0').filter(Boolean).map((f) => [f, holdBack(dir, f)]).filter(([, why]) => why);
      if (risky.length) {
        say(`These are in your history, and would go to GitHub:\n${risky.map(([f, why]) => `  ${f}  ${why}`).join('\n')}`);
        if (!await yes('Send them all the same?', 'n')) { say('Nothing was sent. Going on without GitHub.'); return false; }
      }
      const count = git('rev-list', '--count', 'HEAD');
      const what = `the branch "${branch}", with ${count} saved version${count === '1' ? '' : 's'},`;
      let r;
      if (empty) {
        if (!await yes(`${slug} is empty. Send ${what} there?`)) return false;
        r = run('git', ['-C', dir, '-c', 'credential.https://github.com.helper=!gh auth git-credential', 'push', '-q', '-u', 'origin', branch]);
      } else {
        const name = await ask('What should it be called on GitHub?', basename(dir).replace(/[^\w.-]+/g, '-'));
        const open = /^pub/i.test(await ask('Who may see it: private (only you) or public (everyone)?', 'private')) ? 'public' : 'private';
        if (!await yes(`Make ${name} on GitHub, ${open}, and send ${what} there?`)) { say('Nothing was sent. Going on without GitHub.'); return false; }
        r = gh('repo', 'create', name, `--${open}`, '--source', dir, '--remote', 'origin', '--push');
      }
      slug = slugOf(tried('remote', 'get-url', 'origin'));
      if (r.status !== 0 || !slug) { say(`GitHub said no: ${(r.stderr || r.error?.message || '').trim().slice(0, 400)}\nGoing on without GitHub. Start again to try it once more.`); return false; }
      say(`It is on GitHub: https://github.com/${slug}`);
    }
    const label = gh('label', 'create', LABEL, '-R', slug, '--description', 'The workshop may build this', '--color', '0B6E5A');
    if (label.status === 0) say(`Put the label "${LABEL}" on an issue there, and it comes in as a card.`);
    else if (!/already exists/i.test(label.stderr)) say(`The label "${LABEL}" could not be made. Make it yourself on GitHub: ${label.stderr.trim().slice(0, 200)}`);
    return true;
  }

  // 7. Money.
  const said = await ask('How many dollars may the agents spend until you close it? With 0 you can look around, and none is asked', '0');
  const dollars = Number(said.replace(/^\$/, ''));
  if (!(dollars >= 0)) say('That is not a number of dollars, so it opens with 0.');
  return { repo: dir, dollars: dollars > 0 ? dollars : 0, github };
}
