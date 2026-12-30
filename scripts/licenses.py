"""The licenses of everything that is built into the program, as those licenses ask."""
import json
import pathlib
import subprocess

meta = json.loads(subprocess.check_output(["cargo", "metadata", "--locked", "--format-version", "1"]))
kinds = {n["id"]: [d["pkg"] for d in n["deps"] if any(k["kind"] is None for k in d["dep_kinds"])] for n in meta["resolve"]["nodes"]}
used, todo = set(), [meta["resolve"]["root"]]
while todo:
    at = todo.pop()
    if at not in used:
        used.add(at)
        todo += kinds[at]
print("neuron-workshop is built with these packages, under their own licenses.")
for p in sorted(meta["packages"], key=lambda p: (p["name"], p["version"])):
    if p["id"] not in used or p["id"] == meta["resolve"]["root"]:
        continue
    print(f"\n{'=' * 78}\n{p['name']} {p['version']}: {p['license'] or 'see below'}\n{p['repository'] or ''}")
    home = pathlib.Path(p["manifest_path"]).parent
    # A package in a folder of its repository may have the license one or two folders up.
    for folder in [home, *([home.parent, home.parent.parent] if "git+" in (p["source"] or "") else [])]:
        texts = sorted(f for f in folder.iterdir() if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE")))
        for f in texts:
            print(f"\n--- {f.name}\n{f.read_text(errors='replace').strip()}")
        if texts:
            break
