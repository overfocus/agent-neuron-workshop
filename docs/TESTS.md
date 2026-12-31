# What your tests may touch

An agent wrote part of what your tests run. So when the workshop runs them, the engine holds them, whichever agent it was:

| | |
|---|---|
| **Write** | the card's folder and a temporary one |
| **Read** | those, your project's git history, and the tools installed on this computer. No other file in your home folder |
| **Reach** | programs on this computer, such as a server the test starts. No other computer |
| **See** | an empty home folder, and not the keys of Claude or GitHub |

There is nothing to install. It works on a Mac, and on Linux with kernel 6.12 or later. On another computer the tests run as you would run them, and
`open` says so.

## If your tests need more

Write `tests.json` in the workshop's folder for your project, `~/.agent-neuron-workshop/projects/<name>-<code>`:

```json
{ "read": ["~/fonts"], "write": ["~/.cache/my-build"] }
```

It counts from the next run on. A folder has to be there already, and what may be written may be read too. `{ "off": true }` turns the hold off for this project.
The file is not read from your project, because agents write there.

A test that fails says that it was held. New tests that seem to fail for what they may not touch are not locked: the agent writes them again, or the card stops
and shows you why.

## What it does not hold

- **What an agent runs by itself** while it works, `npm test` included. The agents are not in a sandbox.
- **`setup` and `npm ci`,** which need the network, and your app when its pages are looked at.
- **On a Mac, who can reach a server.** If a test opens its server on every address, other computers can reach it while it runs.
- **Some tests cannot run held:** those that use another site, list the programs that are running, or start Docker.
