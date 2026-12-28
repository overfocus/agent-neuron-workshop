# agent-neuron-workshop

From an idea to merged code, as one agent-neuron network. Read [README.md](README.md) first.

- Run `npm run check` before you finish. It needs `neuron-engine`, git, and `agent-neuron-factory` and `agent-neuron-pr` beside this repo. No model, no money.
- The rules are in `src/board.mjs`, and `test/board.test.mjs` pins them. A new route changes the network file, the board and its test together.
- **Nothing merges without a person's yes at the desk, nothing merges into `main`, and nothing is pushed.** Keep it so.
- **The build and the review are other repos' networks.** Use them as they are; a change to them goes to their repo first. `src/workshop.mjs` swaps only the review's two ends.
- Work of a failed try is moved aside (`-try1`), never deleted.
- `openWorkshop` refuses to run without a folder of scripted agents. Real agents cost money: that is step 2, and needs a person's yes.
- Use made-up data in tests and examples.
