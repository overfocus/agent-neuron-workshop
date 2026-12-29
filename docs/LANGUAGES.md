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

Commands are plain words, without quotes or a shell. If you need more, put it in a script and name the script.

- **Only you change this file.** It says what agents may run, so an agent that changes it ends its card.
- **It counts from the project branch.** Commit it before you open the workshop the first time. Later, merge it into `workshop`.
- **Keep tests where they are seen as tests:** in a folder `test` or `tests`, or named like `split_test.cpp` or `test_split.cpp`.
- **Let the build find its files by itself,** as `$(wildcard tests/*.cpp)` does. If a new test has to be added to a list by hand,
  the file with that list is locked with the test, and the builder cannot add its own code to it.
- **Have git ignore what the build makes.** A file left lying about makes an agent's work unusable.
- This is not a sandbox: `make` runs whatever the Makefile says.

A test in `tests/run.rs` takes a C++ project from a card to merged code, with scripted agents. Claude Sonnet has built two small C++ cards.
