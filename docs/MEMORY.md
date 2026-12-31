# Lessons: what one card teaches the next

**Status: decided (2026-12-31): only a person keeps a lesson, the list is private and at most 20, and the engine gets an example. Step 1 is built.**

The wish: memory that grows from run to run. Today a reason you give stays with its card. The next card starts without it.

## What there is to learn from

The four boards on the maintainer's computer, read on 2026-12-31:

| | |
|---|---|
| Cards | 25 |
| Built | 12 |
| With a reason from a person who sent it back | 0 |
| Built more than once, by the board's count | 0 |

The boards show only what they kept, and the count of tries starts again when a person sends a card back. Still, it is little. **Something that learns by itself would have
nothing to learn from.** So the first step is small, and the later ones wait until there is something to measure.

A project also has a memory already: its `AGENTS.md`. All four projects have one. It is in git, reviewed and shared. Lessons should lead there, not compete with it.

## The design

**A lesson is a sentence or two that you kept, and that every later card is held to.**

1. **You keep it.** Where you send a card back, a box says "Keep this for every card". The page also has a list of the lessons, where you can write, change and remove them.
2. **Every stage gets it.** The planner, the writer of the tests, the builder and the check each get the list, under a name of its own: `lessons`.
3. **The check holds the card to it.** It has to answer to each lesson by its id, also to say that one does not apply. Without this a lesson is only advice.
4. **You see it work.** At Approve, the notes say what the check found for each lesson, and "NOT CHECKED" for one it did not answer to. The list shows the card each one came from.

| Question | Answer |
|---|---|
| Where is it kept? | With the board, in the workshop's own folder. Not in the repository: what you say when you refuse something may be private, and the repository may be public |
| How much? | At most 20 lessons of 300 characters. A full list asks you to remove one |
| What wins? | What you said on the card itself, then its spec, then a lesson. A lesson is older and knows less of this card |
| Do reviewers get it? | No. They judge only the lines, as today |
| Can an agent write one? | No. It may suggest one, in step 2 |

**"Put it in the project"** turns a lesson into a card that adds it to `AGENTS.md`. The card is built, checked and approved as any other, and the lesson leaves the list once it is
merged. Then every tool that reads the file knows it, and so does everybody else on the project.

## Why no agent may keep a lesson

A lesson steers every later card. Cards can come from GitHub issues, which anyone may write, and what an agent read there could end up in a lesson it made. A bad change is caught at
Approve once. A bad lesson would come back on every card, and nobody would look for it there. So a person's press is the only way in.

## Steps

1. **Lessons you keep**: the box, the list, the four stages, the check. No new call of an agent. Each call reads a few hundred words more at most.
2. **Lessons an agent suggests**: when a card needed more than one build, the builder may say what would have saved the first. You keep it or drop it, as you do with other
   suggestions.
3. **Whether it helps**: count how often a check failed on a lesson, and show it. One that has not mattered in 20 cards is offered for removal.

Step 2 waits until some cards have been built more than once. Step 3 waits until there are lessons.

## The engine

It needs nothing new. A run can carry its trails to the next one (`--journal`), a neuron can own a file, and a person can stand before whatever writes to it. What is missing is an
example: **a memory any network can use, where one neuron may write and only after a person's yes**, held to that by `--confine`. It would live in agent-neuron's `examples/`, and is
useful without the Workshop.

## What this would not give

- **An agent that gets better by itself.** It follows what you kept, and no more.
- **Search over old work.** Every lesson goes to every card. That holds for 20 and not for 2000.
- **A memory shared between projects.** Each project has its own list. `AGENTS.md` is how a lesson travels.
- **Proof that a lesson was followed.** The check is an agent too. It says what it observed, and you see it.

## Other ways, and why not

| Way | Why not |
|---|---|
| Write to `AGENTS.md` at once | It would put your words in a repository that may be public, and change a file every tool reads, without a look at it |
| Let an agent sum up each finished card | A paid call for each card, about work that mostly went right, and the danger above |
| A search over all old cards | A store and an index for 12 cards |
| Resume the last builder's session | Long sessions cost more with each card, and nobody can read or correct what they hold |
