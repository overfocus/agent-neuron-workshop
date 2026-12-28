# agent-neuron-workshop

Say what you want, and get it as small, tested, reviewed changes, each merged only when you say yes. The whole of it is one
[agent-neuron](https://github.com/overfocus/agent-neuron) network that joins up four things that existed apart: a planner, a
board, [a factory's build](https://github.com/overfocus/agent-neuron-factory) and
[a reviewer](https://github.com/overfocus/agent-neuron-pr).

```text
your idea ─> plan ─> cards ─> you pick ─> build ─> review ─> you approve ─> project branch
               │       ▲                   ▲          │            │
          a question   └── small findings  └──────────┴─ sent back ┘
            for you
```

**It has built one real card.** On 2026-12-28 Claude Sonnet planned, tested, wrote, checked and reviewed one small function in
the demo's made-up project, for $0.65 in all, and a person merged it. It passed the first time, and one reviewer was asked. So
a card that is sent back, gets stuck or runs out of money has only been seen with the scripted agents. They answer from a script, and
their costs are pretend; everything else in the demo is real: git, the locked tests, the reviewer's rules and the merges.

## Try it

It needs Node 22, git, `neuron-engine` v0.22.1 or later, and the factory and the reviewer checked out beside this repo.

```sh
npm run demo -- --open       # a page: you decide. Try the idea "let friends split a bill"
npm run demo -- --headless   # a scripted person decides, about 15 seconds
npm run check

# Real agents, on your Claude account, on the same made-up project: at most $3 in all
npm run demo -- --with claude --limit 3 --open
```

In the demo the reviewer sends one card back, and another gets stuck because its builder changed a locked test.

## On a project of yours

```sh
npm link                                                # once, in this repo: it makes the command `neuron-workshop`
neuron-workshop open ~/code/my-project --limit 3 --page   # agents may spend $3 until you close it
neuron-workshop open ~/code/my-project --page             # look, write cards, merge: no agent that costs money is asked
neuron-workshop list
neuron-workshop close ~/code/my-project
```

It runs by itself, so the terminal it was opened from can be closed. `--stay` keeps it in the terminal instead, until Ctrl-C.
Opening it again goes on where it was. A restart of the computer closes it. It keeps its board and the cards' folders in
`~/.agent-neuron-workshop/projects`, not in your project. In your repository it makes branches: `workshop`, and one for each card.

### Other models

Each job has a model of its own: `plan`, `tests`, `build`, `verify` and `review`. All of them start as Claude Sonnet. Change one
under "Who does what" on the page, or with the command, while the workshop is open or not. It counts from the next call on.

```sh
neuron-workshop models ~/code/my-project                                    # who does what
neuron-workshop models ~/code/my-project build=opus review=ollama:qwen3-coder
neuron-workshop models ~/code/my-project build=                             # back to the one it came with
```

- **A name such as `opus`** is a model of Claude Code, on your account.
- **`ollama:<model>` and `lmstudio:<model>`** are models on this computer, and free. The model needs a long context: Ollama
  says 64k or more.
- **`openrouter:<maker>/<model>`** is any of the models OpenRouter has, paid with your key there.
- **Any other agent** goes in `~/.agent-neuron-workshop/agents.json`, and is then used as `<name>:<model>`. The names you list
  under `models` are offered when you choose.

For the first three Claude Code still does the work, so its limits on tools hold. OpenRouter says it is made for Claude's models
and may not work right with others.

```json
{
  "openrouter": { "key": "…", "models": ["qwen/qwen3-coder"] },
  "gateway": { "env": { "ANTHROPIC_BASE_URL": "https://models.example.com", "ANTHROPIC_AUTH_TOKEN": "…" } },
  "mine": { "command": ["node", "/path/to/my-agent.mjs"] }
}
```

With `env`, Claude Code runs with another service behind it, one that speaks Anthropic's API. With `command`, your program gets
the job on its standard input, in the project's folder: `{ job, model, system, prompt, schema, writes, usd }`. It prints
`{ "answer": …, "usd": 0.12 }`, where the answer fits `schema`. For `tests` and `build` it also commits its work. Say `"free": true`
if it costs nothing; an agent that does not say what it cost counts as its cap. Keep the file to yourself if a key is in it.

**An agent with `command` is not held to the list of tools, or to its cap:** what it may do and spend is up to that program. The
locked tests, the review and your yes are the same for everyone.

The factory runs a card's tests only through `npm` or `node`. A project in another language needs a `package.json` whose
`test` script runs its tests, such as `"test": "cargo test"`, and tests in files of their own, because those files are locked.

### For a program that wants to drive it

While a workshop is open, `open.json` in its folder holds the page's address, with its token. What the page uses is all there is:

| Request | What it does |
|---|---|
| `GET /events` | The whole board as JSON, again after every change (server-sent events) |
| `POST /do` | One action, as JSON: `idea`, `add`, `edit`, `ready`, `back`, `drop`, `redo`, `priority`, `choose`, `model` or `close` |
| `GET /diff?id=c2` | What a card changes, as text |

## How it works

| Step | What happens |
|---|---|
| **Plan** | Reads the project and makes at most eight small cards, each with its own checks. It may ask you a question first |
| **Board** | Keeps the cards in a file, starts the most urgent one that you made ready, and decides every next step |
| **Build** | The factory's network, inside this one. One agent writes the tests and they are locked, another writes the code, a third checks it |
| **Review** | The reviewer's network, inside this one. Each risky part of the change gets a question of its own |
| **Approve** | You see the change and what was found. Merge it, send it back in your own words, or drop it |
| **Land** | Merges it in a folder of its own, runs the tests on the merged code, and only then moves the project branch |

- **Your `main` is safe.** Finished cards go into a branch called `workshop`. Nothing is pushed, and your own checkout is left alone.
- **One card at a time,** so each starts from what the last one left. A stuck card lets the next one go ahead.
- **It stops and asks** after three builds of a card, or when the card reaches its limit, $3 unless you say otherwise.
- **A small finding is not lost.** Once the card is merged, it comes back as a card of its own.
- **You can close it.** Open it again, and questions are asked again; a build that was cut off waits for you as a stuck card.

## What it may spend

The factory lets one build cost $10, and the reviewer has no cap. So here every call of an agent goes through
[`agents/capped.mjs`](agents/capped.mjs), which gives it a lower cap and a cheaper model:

| Call | Cap | |
|---|---|---|
| Planning | $0.50 | |
| Writing the tests | $1.00 | |
| Writing the code | $1.50 | each build |
| The check | $0.50 | each build |
| One reviewer | $0.25 | up to seven for a review |

They are in [`agents/caps.json`](agents/caps.json). A call never gets more than what its card has left, or what the whole
workshop has left if you gave it a limit. The money is set aside before the call starts, so reviewers who are asked at the
same time cannot spend it twice. A call that dies without saying what it cost counts as its whole cap.

The rules are in [`src/board.mjs`](src/board.mjs), and the network in [`network/workshop.network.json`](network/workshop.network.json).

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
- **No other model has built a real card yet.** Swapping is tested with made-up agents, and with Claude Code pointed at a made-up
  server. A small local model may well fail at the longer jobs.
- **The agents are not in a sandbox.** They are held to a list of tools, as in the factory.
- The page opens on this computer only.
