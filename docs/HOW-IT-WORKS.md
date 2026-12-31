# How it works

| Step | What happens |
|---|---|
| **Plan** | Reads the project and makes at most eight small cards, each with its own checks. It may ask you a question first, and suggest what to do later if you ask for that |
| **Board** | Keeps the cards in a file, starts the most urgent one that you made ready, and decides every next step |
| **Build** | A network inside this one. One agent writes the tests and they are locked, another writes the code, a third checks it, with pictures of the pages if the project says how its app starts |
| **Review** | A network inside this one. Each risky part of the change gets a question of its own |
| **Approve** | You see the change and what was found. Merge it, send it back in your own words, or drop it |
| **Land** | Merges it in a folder of its own, runs the tests on the merged code, [held](TESTS.md), and only then moves the project branch |

- **Your `main` is safe.** Finished cards go into a branch called `workshop`. Your own checkout is left alone, and nothing is pushed unless you publish.
- **One card at a time,** so each starts from what the last one left. A stuck card lets the next one go ahead.
- **It stops and asks** after three builds of a card, or when the card reaches its limit, $3 unless you say otherwise.
- **Your reasons stay with the card.** Everything you said when you sent it back goes to each next builder and check, whichever model
  has the job, and you see it again when you are asked to approve. The reviewers are not told: they judge only the lines.
- **You can say something once.** "Keep this for every card" makes a reason a lesson: every later card gets it, and its check has to answer to it. If the
  check did not, you are told when you are asked to approve. Only you can keep, change or remove one ([docs/MEMORY.md](MEMORY.md)).
- **A small finding is not lost.** Once the card is merged, it comes back as a card of its own.
- **You can close it.** Open it again, and questions are asked again; a build that was cut off waits for you as a stuck card.

## What it may spend

Every call of an agent goes through one place, [`src/agent.rs`](../src/agent.rs), which gives it its cap and its model:

| Call | Cap | |
|---|---|---|
| Planning | $0.50 | |
| Writing the tests | $1.00 | |
| Writing the code | $1.50 | each build |
| The check | $0.50 | each build |
| One reviewer | $0.25 | up to seven for a review |

They are in [`src/caps.json`](../src/caps.json). A call never gets more than what its card has left, or what the whole
workshop has left if you gave it a limit. The money is set aside before the call starts, so reviewers who are asked at the
same time cannot spend it twice. A call that dies without saying what it cost counts as its whole cap.

The rules are in [`src/board.rs`](../src/board.rs), and the network in [`network/workshop.network.json`](../network/workshop.network.json).

## For a program that wants to drive it

While a workshop is open, `open.json` in its folder holds the page's address, with its token. What the page uses is all there is:

| Request | What it does |
|---|---|
| `GET /events` | The whole board as JSON, again after every change (server-sent events) |
| `POST /do` | One action, as JSON: `idea`, `add`, `edit`, `ready`, `back`, `drop`, `redo`, `priority`, `choose`, `plan` (a card, as several), `suggestion` (`to`: `issue`, `card` or `drop`), `lesson` (`to`: `add`, `edit`, `remove` or `project`), `model`, `publish` or `latest` (each with the `commit` you were shown) or `close` |
| `GET /publish`, `GET /latest` | On a project opened with `--github`: what publishing would push, and what is new on GitHub |
| `GET /diff?id=c2` | What a card changes, as text |
