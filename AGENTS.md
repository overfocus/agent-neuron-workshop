# agent-neuron-workshop

From an idea to merged code, as one agent-neuron network. Read [README.md](README.md) first.

- Before you finish: `cargo fmt`, `cargo clippy --release --all-targets` and `cargo test --release`. They need git, and the C++ test needs `c++` and `make`, and the tests of `src/look.rs` need `python3` and Chrome. No model, no money.
- It is one program and needs no Node: the engine and the terminal board are crates, at the commits in `Cargo.toml`. When the engine moves, move `ENGINE` with it.
- The rules are in `src/board.rs`, and `tests/board.rs` pins them. A new route changes the network file, the board and its test together.
- **Nothing merges without a person's yes at the desk, nothing merges into `main`, and nothing is pushed but by `publish`:** a person's press, on a project opened with `--github`, for the commit they were shown. Only the project branch, never `main`, never by force. The one other push is `start`'s first upload of a new project, after a yes that names it. The one other thing that goes out is an agent's suggestion, posted as an issue on a person's press, after they were shown it. Keep it so.
- Agents cannot delete a file. A builder lists what should go, and `delete` in `src/lock.rs` does it: only what git has, and never a test, a locked file or `factory.json`.
- `src/live.rs` writes down what is being done, for a person to see. Nothing is decided on it, and it keeps commands and file names, never
  what a file holds.
- `scripts/release.sh` builds the downloads for Mac and Linux on a Mac, and `--draft` puts them on GitHub as a draft. Only a person publishes it. Raise the version
  in `Cargo.toml` first. It refuses a program that names the home folder of whoever built it.
- **The project's tests are run through `test` in `src/hold.rs` and nowhere else.** `tests.json` is a person's: never read it from the project, and never write it for them.
- `src/look.rs` opens the pages. It only looks, and no agent gets the browser: keep it so.
- The project branch moves only through `src/merge.rs`, which tests what came out of the merge first.
- **The build and the review are ports** of agent-neuron-factory (`src/build.rs`, `src/lock.rs`, `prompts/`) and agent-neuron-pr (`src/review.rs`), which are still Node programs of their own. A fix here may be needed there too, and the other way round: say so.
- Work of a failed try is moved aside (`-try1`), never deleted.
- **Every call of an agent goes through `ask` in `src/agent.rs`,** which keeps to the caps and writes down the cost. A new job needs a cap in `src/caps.json`. Which model has a job is decided in `src/models.rs`.
- Never run `demo --with claude`, or `open` or `start` with a limit, without a person's yes: it costs money. The tests and the demo never do.
- Use made-up data in tests and examples.
