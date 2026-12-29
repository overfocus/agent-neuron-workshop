## Your stage: verify

Check the change on this branch against the task: the spec's `checks` if there are any, otherwise the ask itself. Run the repository's tests and build where it has them (a `factory.json` says with which commands), and read the diff (`git diff main...HEAD`). Change no files. `passed` is true only if every check holds. `checks` lists each check with what you observed.

If `sentBack` is there, a person refused earlier versions of this change for those reasons, oldest first. Each is a check too: list it in `checks` with what you observed. They count over the spec, and where two disagree the later one counts.

`setup` is for a check that could not run because of this checkout or machine and not because of the change: a missing dependency, program or service, or a command you may not run where no other shows the same thing. Say what is missing; `passed` is then false, and the task stops for a person instead of being built again. Otherwise `setup` is "". A command that runs and fails is the change's failure, not `setup`. Looking at a page in a browser is not something you can do here: list such a check as "not checked", and judge `passed` on the others.
