"""Splits the Maestro flows across the emulator jobs of `.github/workflows/android-e2e.yml`.

The split lives in `shards.txt`, one flow per line: `<flow> <shard> <seconds>`. A shard runs
its flows in file order. A flow in `flows/` that the file does not list still runs, on the
shard with the fewest listed seconds, so a new flow is never skipped. Only `tour-*` stays out.

    python3 -I shards.py plan [flow ...]      the job matrix as JSON; flows given = one job
    python3 -I shards.py balance results.tsv... [--shards N]   (default 3)
                                              a new shards.txt from measured flow times
"""

import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
SHARDS_FILE = HERE / "shards.txt"
UNMEASURED_S = 60
# `balance ... > shards.txt` empties the file before it runs, so the count is not read from it.
DEFAULT_SHARDS = 3
# Lanes the workflow runs outside the emulator jobs.
NOT_FLOWS = {"terminal-live", "self-update"}
# Flows that need a service outside the repository, and whose. Each runs on an emulator of its own
# that may fail: the job goes red, the round does not, and the summary says why. Named in a
# dispatch (`-f flows=notifications`), such a flow counts like any other.
OUTSIDE = {"notifications": "the internet and Google's push service"}
# Flows that run first on their shard: chat-open reads the seeded chat's own reply, which a
# flow that sends into that chat (send, stop, review, ...) replaces.
RUNS_FIRST = {"chat-open"}
# Two flows that may not share a server, and why. `plan` stops when one job would run both.
APART = {("files-git", "launch-worktree"): "a new worktree leaves a .gitignore in alpha-app, and files-git counts the changed files there"}

# The picture tour (`tour-home`, ...) replaces the data of the other flows, so it runs by name only.
BY_NAME = "tour-"

HEADER = """\
# Which emulator job of android-e2e.yml runs each Maestro flow: <flow> <shard> <seconds>.
# Seconds are the flow's last measured CI time. A shard runs its flows in this order.
# A flow missing here still runs, on the shard with the fewest listed seconds. Only `tour-*` does not.
# Keep chat-open first on its shard (RUNS_FIRST in shards.py says why).
# Rebalance from the results.tsv of a green run (the logs artifacts):
#   python3 -I apps/android/e2e/shards.py balance results.tsv... > apps/android/e2e/shards.txt
"""


def read_shards() -> list[tuple[str, int, int]]:
    rows = []
    text = SHARDS_FILE.read_text() if SHARDS_FILE.exists() else ""
    for line in text.splitlines():
        line = line.split("#", 1)[0].strip()
        if not line:
            continue
        flow, shard, seconds = line.split()
        if flow in OUTSIDE:
            continue
        rows.append((flow, int(shard), int(seconds)))
    return rows


def all_flows() -> list[str]:
    """The flows of a full round."""
    names = (p.stem for p in (HERE / "flows").glob("*.yaml"))
    return sorted(name for name in names if not name.startswith(BY_NAME))


def keep_apart(job: str, flows: list[str]) -> None:
    for (one, other), why in APART.items():
        if one in flows and other in flows:
            sys.exit(f"::error::{one} and {other} cannot run in one job ({job}): {why}.")


def assign() -> dict[int, list[str]]:
    rows = read_shards()
    shards: dict[int, list[str]] = {}
    load: dict[int, int] = {}
    for flow, shard, seconds in rows:
        shards.setdefault(shard, []).append(flow)
        load[shard] = load.get(shard, 0) + seconds
    listed = {flow for flow, _, _ in rows}
    for flow in all_flows():
        if flow in listed or flow in OUTSIDE:
            continue
        lightest = min(load, key=lambda s: (load[s], s))
        print(f"::warning::{flow} is not in shards.txt; it runs on shard {lightest}", file=sys.stderr)
        shards[lightest].append(flow)
        load[lightest] += UNMEASURED_S
    for shard, flows in shards.items():
        keep_apart(f"shard {shard} in shards.txt", flows)
    return dict(sorted(shards.items()))


def plan(requested: list[str]) -> dict:
    selected = [f for f in requested if f not in NOT_FLOWS]
    if selected:
        keep_apart("the flows you named", selected)
        return {"include": [{"shard": "selected", "name": "selected flows", "flows": " ".join(selected)}]}
    if requested:
        return {"include": []}
    shards = assign()
    rounds = [
        {"shard": str(n), "name": f"shard {n} of {len(shards)}", "flows": " ".join(flows)}
        for n, flows in shards.items()
    ]
    outside = [
        {"shard": flow, "name": f"{flow}, may fail", "flows": flow, "service": service}
        for flow, service in OUTSIDE.items()
    ]
    return {"include": rounds + outside}


def balance(paths: list[str], count: int) -> str:
    seconds: dict[str, int] = {}
    for path in paths:
        for line in Path(path).read_text().splitlines()[1:]:
            parts = line.split("\t")
            if len(parts) >= 3 and parts[2].isdigit() and parts[0] not in OUTSIDE and not parts[0].startswith(BY_NAME):
                seconds[parts[0]] = int(parts[2])
    for flow, _, old in read_shards():
        seconds.setdefault(flow, old)
    for flow in all_flows():
        if flow not in OUTSIDE:
            seconds.setdefault(flow, UNMEASURED_S)
    # Longest first onto the lightest shard: within 4/3 of the best split.
    load = {n: 0 for n in range(1, count + 1)}
    placed: dict[int, list[str]] = {n: [] for n in load}
    for flow in sorted(seconds, key=lambda f: (-seconds[f], f)):
        barred = {other for pair in APART if flow in pair for other in pair}
        free = [n for n in load if not barred & set(placed[n])]
        if not free:
            sys.exit(f"::error::{count} shards are too few to keep {flow} apart (APART in shards.py).")
        n = min(free, key=lambda s: (load[s], s))
        placed[n].append(flow)
        load[n] += seconds[flow]
    for n in placed:
        placed[n].sort(key=lambda f: f not in RUNS_FIRST)
    lines = [HEADER]
    for n, flows in placed.items():
        lines.append(f"# shard {n}: {load[n]} s")
        lines += [f"{flow} {n} {seconds[flow]}" for flow in flows]
        lines.append("")
    return "\n".join(lines).rstrip() + "\n"


def main() -> None:
    args = sys.argv[1:]
    if args[:1] == ["plan"]:
        print(json.dumps(plan(" ".join(args[1:]).split())))
    elif args[:1] == ["balance"]:
        rest = args[1:]
        if "--shards" in rest:
            i = rest.index("--shards")
            count = int(rest[i + 1])
            rest = rest[:i] + rest[i + 2 :]
        else:
            count = DEFAULT_SHARDS
        sys.stdout.write(balance(rest, count))
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
