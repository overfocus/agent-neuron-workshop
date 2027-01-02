# How you are told

A card that is ready for your yes, a card that is stuck and a question of the planner all wait for you. On a Mac a
notification says so. To be told in another way, write one file, `~/.agent-neuron-workshop/notify.neuron.json`. It is used
for all your projects, from the next time each is opened.

**A service that takes any JSON** needs only its address:

```json
{ "version": "1.0", "http": "https://notify.example.com/my-topic" }
```

**Anything else** is a program, which gets one notice on its standard input:

```json
{ "version": "1.0", "run": ["node", "tell.mjs"], "env": ["NOTIFY_URL"], "timeout": 10000, "retry": { "times": 3, "wait": 5000 } }
```

`tell.mjs` is looked for beside the file, and `NOTIFY_URL` may be in a `.env` file there. The engine has
[two to copy](https://github.com/overfocus/agent-neuron/tree/main/examples/notify), for a webhook and for macOS, and its
README says what a notice holds.

- **What you are told:** that something waits for you, once more when a quarter of its day is left, and that it no longer
  waits.
- **It names your project and not the card**, because whoever carries the notice can read it. `open --notify-text` adds the
  card's title and what is asked. Say it each time you open the project.
- **It goes one way.** You answer on the page or in `watch`. The page's address is never in a notice.
- **It takes the place of the Mac's notifications**, but for one: checks that failed on GitHub are no question of the
  workshop, so they are still told by the Mac alone. GitHub can tell you of them itself.
- **If it fails**, the card still waits on the page, and `open.log` in the project's folder under
  `~/.agent-neuron-workshop/projects` has a line that starts with `notify failed:`. A file that cannot be used is said when you open the project.
- `--quiet` turns all of it off. The demo never uses it.
