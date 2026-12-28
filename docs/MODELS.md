# Who does what: choosing models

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
