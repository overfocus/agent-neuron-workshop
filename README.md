# agent-neuron-workshop

**Say what you want built. Decide what gets in.**

The workshop is a small AI software team on your own computer. It plans your idea, writes the tests and the code, and reviews the
result. Then it stops and asks you. Nothing is merged without your yes, your `main` is never touched, and nothing is pushed unless you publish it.

![The workshop's board, with a finished card waiting for a yes](docs/board.png)

[See it build a real change](https://neuron.kevinferron.com/workshop) in your browser, with nothing to install.

## Try it, free

This runs the whole thing on a made-up project, with scripts in place of the agents. No account, no model, no cost.

You need [Node](https://nodejs.org) 22 or later, git, and [Rust](https://rustup.rs) to install the engine that runs it:

```sh
cargo install --git https://github.com/overfocus/agent-neuron --rev 23def81308ec1696f0afa4d6bf27fe6a6c42970b --locked agent-neuron-engine-rs

git clone https://github.com/overfocus/agent-neuron-workshop
cd agent-neuron-workshop
npm install
npm run demo -- --open
```

Try the idea "let friends split a bill", and start the cards it makes. One gets sent back by a reviewer, and one gets stuck
because its builder changed a locked test. You decide what happens. `--open` opens the page on a Mac; elsewhere, open the address it prints.

## Use it on a project of yours

This one costs money: the agents are [Claude Code](https://claude.com/claude-code), on your account. You say how much they may spend.

```sh
npm link                                                  # once: it makes the command `neuron-workshop`
neuron-workshop start ~/code/my-project                   # the first time: it asks what it needs to know, and opens it
neuron-workshop open ~/code/my-project --limit 3 --page   # at most about $3, until you close it
neuron-workshop close ~/code/my-project
```

1. **Say what you want** in a sentence or two. If something is unclear, the planner asks first.
2. **Pick a card.** Each one is a small piece, with a list of what must be true when it is done.
3. **Wait, or don't.** It keeps going if you close the terminal. `open` again goes on where you left it.
4. **Say yes, or say what is wrong.** You see the change, what the reviewers found and what it cost.

Without `--limit` you can look, write cards and merge, but no agent that costs money is asked. Finished cards go to a branch called
`workshop`, for you to merge into `main` yourself. The board and the working copies are kept in `~/.agent-neuron-workshop`.

**New to git or GitHub?** `start` sets up what is missing: a saved history of your project, the name on it, how it is tested, and, if you
want, a private project on GitHub. It says what it will do before each step, and holds back files that look like secrets. It goes by
their names and by common kinds of keys, so read the list before you say yes. You can stop, and run it again later.

Without `start`, your project must be a git repository with at least one commit, with its tests in files of their own, because those files are locked.
An npm project needs nothing more. In any other language, [say how it is tested](docs/LANGUAGES.md) in a small file, `factory.json`:

```json
{ "test": "make test", "run": ["make", "clang++"], "locked": ["Makefile"] }
```

## From GitHub issues to a pull request

```sh
neuron-workshop open ~/code/my-project --limit 3 --github --page
```

- **Issues come in as cards.** Put the label `workshop` on an open issue. It turns up in the backlog within a minute, and its
  task list becomes the card's checks. You start it, as any card.
- **Only your own label counts.** Anyone can write an issue on a public project, and agents act on its text. So a label that somebody
  else set is left out, and so is an issue that was edited after you labelled it. The page says so.
- **You publish.** The button shows what would go out. Then it pushes the `workshop` branch and opens a pull request that closes the
  issues, or brings the open one up to date. You merge it on GitHub, with a merge commit and not a squash.
- **Bring in the latest.** The page says when GitHub has work that new cards would not start from. The button shows it, tests it
  together with your cards, and only then puts it into the `workshop` branch. Your own files are left alone.

It needs [`gh`](https://cli.github.com), signed in, and a remote `origin` on GitHub. `start` sets both up. Without `--github`, nothing is read or pushed.
An issue comes in once: what is changed or commented there later does not reach the card.

**Prefer the terminal?** [agent-neuron-workshop-tui](https://github.com/overfocus/agent-neuron-workshop-tui) shows the same board there.

## Pick your own team

Planning, tests, code, checks and reviews can each go to a different model, and you can swap one while it works:

```sh
neuron-workshop models ~/code/my-project build=opus review=ollama:qwen3-coder
```

Claude, a free model on your own computer, anything on OpenRouter, or a program you wrote: see [choosing models](docs/MODELS.md).

## How far it has been tried

Four real cards, all small, all with Claude Sonnet, on 2026-12-28. One was a function in the demo's project ($0.65 with planning). The other three
are the start of the terminal program ($1.15, $1.72 and $1.76, without planning). Every one was right on its first build, and one stopped before that because an
agent left a file behind. So work that is sent back, or runs out of money, has only been seen with scripts. It has only been run on a Mac.

## Limits

- **A limit can be passed by one reply.** Claude Code looks at its cap after each reply, so the last one can go over it. The
  costs are its own estimates, not your bill.
- **Agents cannot delete a file.** The factory lets them write files, not remove them. One left a temporary file behind, and its
  tests could not be used. They are told now not to make one. If it happens again, the stuck card offers to keep its tests: the
  file is moved to `left/` in the workshop's folder, and the tests are checked again before they are locked.
- **A build that runs out of money starts again from nothing.** What it did so far is kept on its branch, and not used.
- **A build cannot be stopped halfway.** "Stop" waits until it is over.
- **Planning is not part of a card's limit,** only of the workshop's, if you gave it one.
- **Folders of failed and dropped cards stay,** as branches in your repo and folders in the workshop's, until you remove them.
- **Only Claude has built a real card.** Swapping is tested with made-up agents, and with Claude Code pointed at a made-up
  server. A small local model may well fail at the longer jobs.
- **The agents are not in a sandbox.** They are held to a list of tools, as in the factory.
- The page opens on this computer only.

## How it is made

It is one [agent-neuron](https://github.com/overfocus/agent-neuron) network. It plugs in two others as they are:
[a factory](https://github.com/overfocus/agent-neuron-factory) that writes the tests first and then the code, and
[a reviewer](https://github.com/overfocus/agent-neuron-pr) that gives each risky part of a change its own question. `npm install`
fetches both. [How it works](docs/HOW-IT-WORKS.md) has the steps, the caps on each call, and how a program can drive it.

`npm run check` runs the tests: free, about 20 seconds. MIT licence.
