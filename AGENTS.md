# agent-neuron-workshop

From an idea to merged code, as one agent-neuron network. Read [README.md](README.md) first.

- Run `npm run check` before you finish. It needs `neuron-engine`, git, and `npm install`, which fetches the factory and the reviewer at the commits in `package.json`. No model, no money.
- The rules are in `src/board.mjs`, and `test/board.test.mjs` pins them. A new route changes the network file, the board and its test together.
- **Nothing merges without a person's yes at the desk, nothing merges into `main`, and nothing is pushed but by `publish`:** a person's press, on a project opened with `--github`, for the commit they were shown. Only the project branch, never `main`, never by force. The one other push is `start`'s first upload of a new project, after a yes that names it. Keep it so.
- The project branch moves only through `src/merge.mjs`, which tests what came out of the merge first.
- **The build and the review are other repos' networks.** Use them as they are; a change to them goes to their repo first, and then the commit in `package.json` moves. `src/workshop.mjs` swaps only the review's two ends.
- Work of a failed try is moved aside (`-try1`), never deleted.
- **Every call of an agent goes through `agents/capped.mjs`,** which keeps to the caps and writes down the cost. A new job needs a cap in `agents/caps.json`. Which model has a job is decided in `src/models.mjs`.
- Never run `--with claude`, or `open` with `--limit`, without a person's yes: it costs money. The tests and the plain demo never do.
- Use made-up data in tests and examples.
