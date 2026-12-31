# A project in any language

An npm project works as it is. For anything else, commit a `factory.json` at the root of your project:

```json
{
  "test": "make test",
  "setup": "make deps",
  "run": ["make", "clang++"],
  "locked": ["Makefile", "third_party"]
}
```

| | |
|---|---|
| `test` | Runs every test, and fails when one does. The agents' tests are run with it, and so is the merged code |
| `setup` | Optional. Run once in each card's fresh folder. What it makes must be ignored by git |
| `run` | Optional. What else the agents may run, whatever words follow it. It takes the place of npm and node |
| `locked` | Optional. Files and folders the builder may not change, besides the tests |
| `page` | Optional. How to start your app, so that its pages are looked at. See below |

Commands are plain words, without quotes or a shell. If you need more, put it in a script and name the script.

- **Only you change this file.** It says what agents may run, so an agent that changes it ends its card.
- **It counts from the project branch.** Commit it before you open the workshop the first time. Later, merge it into `workshop`.
- **Keep tests where they are seen as tests:** in a folder `test` or `tests`, or named like `split_test.cpp` or `test_split.cpp`.
- **Let the build find its files by itself,** as `$(wildcard tests/*.cpp)` does. If a new test has to be added to a list by hand,
  the file with that list is locked with the test, and the builder cannot add its own code to it.
- **Have git ignore what the build makes.** A file left lying about makes an agent's work unusable.
- This is not a sandbox: `make` runs whatever the Makefile says. Only [the tests the workshop runs](TESTS.md) are held.

## Let it look at your pages

If your project has pages, say how the app is started. This is all an npm project needs in its `factory.json`:

```json
{
  "page": { "start": "npm run dev -- --port 4100", "url": "http://localhost:4100", "look": ["/", "/pricing"] }
}
```

After each build, once the tests pass, the workshop starts the app and opens those pages in the Chrome on your computer, as wide as a phone and as a
desktop. The agent that checks the change gets the pictures, and what went wrong on the pages. You see them too, when you are asked for your yes.

- **It only looks.** Nothing is clicked or typed, and no agent gets the browser. What needs a click is "not checked".
- **Give it a port of its own.** If something answers there already, the card stops and asks you: that could be another version of your app. The port is also in `PORT`.
- **One to six pages.** Without `look` it is `/`. A picture ends after 1600 pixels.
- **An app that doesn't start goes back to the builder,** with what it printed. It has 90 seconds to answer.
- **Chrome gets a new, empty profile,** so it is never signed in as you. A page behind a login shows the login.
- **It needs Chrome,** Chromium, Edge or Brave. If yours is somewhere else, name it in `CHROME`.

A `factory.json` with only `page` leaves the tests to npm. An older workshop, and agent-neuron-factory, refuse a file that has `page` in it.

A test in `tests/run.rs` takes a C++ project from a card to merged code, with scripted agents. Claude Sonnet has built two small C++ cards.
