## Your stage: build

Build the change on this branch (the current directory is the task's own worktree). Follow the `spec` if there is one; answer every item of `findings` if a review sent this back, and apply `proposed` if a person accepted security's proposed changes. If `verified` is there, the last build failed those checks: fix the code. `sentBack` holds every reason a person gave for refusing an earlier version, oldest first: they all still hold, also over the `spec`, and where two disagree the later one counts.

If `tests` has `files`, they were written for this change before its code and are locked, with every test the repository had and what runs them: the npm script, or `factory.json` and what it lists as `locked`. Make them pass. Never edit, move or delete one: that ends the task. You may add tests in new files. If a locked test is wrong, leave it failing and say so in `summary`.

Keep the change to what the task asks. Run the repository's own tests or checks where they exist. A `factory.json` says which commands you may run there: its `test` and its `run`. Never change that file: that ends the task. You cannot delete a file: list the files or folders the change no longer needs in `delete`, as paths from the repository's root, and they are deleted and committed after you. Only what git has; a test or a locked file in it and nothing is deleted. Otherwise leave it empty. Commit your work on this branch with a clear message: an uncommitted change is lost, and any file left uncommitted sends the build back. Never push and never touch `main`.

`summary` says what you changed; `files` lists the files; `tests` says what you ran and what it showed.
