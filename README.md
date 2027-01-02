# agent-neuron-workshop

**Say what you want built. Decide what gets in.**

The workshop is a small AI software team on your own computer. It plans your idea, writes the tests and the code, and reviews the
result. Then it stops and asks you. Nothing is merged without your yes, your `main` is never touched, and nothing is pushed unless you publish it.

![The workshop's board, with a finished card waiting for a yes](docs/board.png)

[See it build a real change](https://neuron.kevinferron.com/workshop) in your browser, with nothing to install.

## Try it, free

This runs the whole thing on a made-up project, with scripts in place of the agents. No account, no model, no cost.

You need git, on a Mac or on Linux. It is one program, with everything in it:

```sh
curl -fsSL https://github.com/overfocus/agent-neuron-workshop/releases/latest/download/install.sh | sh
neuron-workshop demo
```

[The script](scripts/install.sh) checks what it downloaded and puts it into `~/.local/bin`. Run it again to get a newer version. If you
have [Rust](https://rustup.rs) and would rather build it: `cargo install --git https://github.com/overfocus/agent-neuron-workshop --locked`.

Try the idea "let friends split a bill", and start the cards it makes. One gets sent back by a reviewer, and one gets stuck
because its builder changed a locked test. You decide what happens. Open the address it prints.

## Use it on a project of yours

This one costs money: the agents are [Claude Code](https://claude.com/claude-code), on your account. You say how much they may spend.

```sh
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
- **You see what is being done.** The page shows the step, how long it takes and what the agent does at the moment. "Details" on a card
  has all it did before. What was spent and what is only set aside for a running call are told apart.
- **It tells you when it needs you.** On a Mac a notification says so, also when the page is not in sight. To be told elsewhere, such as on
  your phone or in a chat, [add a notifier of your own](docs/NOTIFY.md). `--quiet` turns it off.
- **A merge that failed can be tried again** with one press, without another review: a slow computer can fail a test that is fine.
- **The cards of one plan wait for each other**, so none is built without what it needs. "Start it anyway" lets one go first. An agent's
  suggestion waits until you say how to tell that it is done.
- **A big issue can be planned first.** Press "Plan it as several cards", and the planner splits it. The pull request closes the issue
  once all of its cards are merged. If you drop one of them, close the issue yourself.
- **New ideas can become issues.** Ask for them in the issue or the idea, and the planner or the builder lists them. You read each one, and then post it
  as an issue, make it a card, or drop it. Nothing is posted by itself.
- **Only your own label counts.** Anyone can write an issue on a public project, and agents act on its text. So a label that somebody
  else set is left out, and so is an issue that was edited after you labelled it. The page says so.
- **You publish.** The button shows what would go out. Then it pushes the `workshop` branch and opens a pull request that closes the
  issues, or brings the open one up to date. You merge it on GitHub, with a merge commit and not a squash.
- **It watches the checks.** The page says how the checks on the pull request stand. Once they are all over and some failed, that comes in
  as a card, with the end of what they printed. You read it and start it, and publish again once it is merged. There is one such card at a time.
- **Bring in the latest.** The page says when GitHub has work that new cards would not start from. The button shows it, tests it
  together with your cards, and only then puts it into the `workshop` branch. Your own files are left alone.

It needs [`gh`](https://cli.github.com), signed in, and a remote `origin` on GitHub. `start` sets both up. Without `--github`, nothing is read or pushed.
An issue comes in once: what is changed or commented there later does not reach the card.

**Prefer the terminal?** `neuron-workshop watch ~/code/my-project` shows the same board there, with keys. Publishing and bringing in
the latest have no keys yet: use `neuron-workshop publish` and `latest`. Planning a card and the suggestions are only on the page.

## See what it looks like

Tell the workshop how your app starts, and it opens your pages after each build, as wide as a phone and as a desktop. The agent that checks the change reads the pictures and the
errors on the page, and you see them before you say yes. [How to set it up](docs/LANGUAGES.md#let-it-look-at-your-pages).

## Pick your own team

Planning, tests, code, checks and reviews can each go to a different model, and you can swap one while it works:

```sh
neuron-workshop models ~/code/my-project build=opus review=ollama:qwen3-coder
```

Claude, a free model on your own computer, anything on OpenRouter, or a program you wrote: see [choosing models](docs/MODELS.md).

## How far it has been tried

Four real cards, all small, all with Claude Sonnet, on 2026-12-28. One was a function in the demo's project ($0.65 with planning). The other three
are the start of the terminal program ($1.15, $1.72 and $1.76, without planning). Every one was right on its first build, and one stopped before that because an
agent left a file behind. The workshop was still a Node program then.

Since it is one Rust program: two small C++ cards, on 2026-12-29 ($0.81 and $0.57), both right on their first build. The first came from a
GitHub issue and went out as a pull request.
So work that is sent back, or runs out of money, has only been seen with scripts. It has only been run on a Mac.

## Limits

- **A limit can be passed by one reply.** Claude Code looks at its cap after each reply, so the last one can go over it. The
  costs are its own estimates, not your bill.
- **Agents cannot delete a file themselves.** A builder lists what its change no longer needs, and the workshop deletes that and tells
  you when you are asked to approve. Never a test or a locked file: those you delete yourself. One agent left a temporary file behind, and its
  tests could not be used. They are told now not to make one. If it happens again, the stuck card offers to keep its tests: the
  file is moved to `left/` in the workshop's folder, and the tests are checked again before they are locked.
- **A check that could not run here does not cost you the code.** The stuck card offers to check it again, to go on because you checked
  it yourself, or to send it back with a note.
- **A build that runs out of money starts again from nothing.** What it did so far is kept on its branch, and not used.
- **A build cannot be stopped halfway.** "Stop" waits until it is over.
- **Planning is not part of a card's limit,** only of the workshop's, if you gave it one.
- **Folders of failed and dropped cards stay,** as branches in your repo and folders in the workshop's, until you remove them.
- **Only Claude has built a real card.** Swapping is tested with made-up agents, and with Claude Code pointed at a made-up
  server. A small local model may well fail at the longer jobs.
- **It looks at pages and doesn't use them.** Say how your app starts, and it takes pictures of the pages for the check and for you. It clicks and types nothing.
- **The agents are not in a sandbox.** They are held to a list of tools, as in the factory. The tests that the workshop itself runs are
  held: they touch your project and no other file of yours, and reach no other computer. [What your tests may touch](docs/TESTS.md).
- The page opens on this computer only.

## How it is made

It is one [agent-neuron](https://github.com/overfocus/agent-neuron) network, with the engine that runs it built in. The steps of the build come
from [agent-neuron-factory](https://github.com/overfocus/agent-neuron-factory) and those of the review from
[agent-neuron-pr](https://github.com/overfocus/agent-neuron-pr), both ported to Rust. Those two are still programs of their own, and a fix in one
does not reach the other by itself. [How it works](docs/HOW-IT-WORKS.md) has the steps, the caps on each call, and how a program can drive it.

`cargo test --release` runs the tests: free, about a minute once it is built. MIT licence.
