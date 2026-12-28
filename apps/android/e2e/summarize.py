"""Job summary for the Android E2E suite: one row per flow, the suite timer and the
start-to-workspace timer from the marks the flows record through the fixture.

    python3 -I summarize.py <out-dir> <suite-seconds>
    python3 -I summarize.py --shards <shard-out-dir>...   every shard's flows in one table
                                                          (a shard of `OUTSIDE` in shards.py may fail)

A shard's out dir is one run of run-suite.sh (results.tsv, suite-seconds.txt, marks.jsonl and a
directory per flow).
"""

import json
import sys
from pathlib import Path

# `python3 -I` leaves the script's own directory out.
sys.path.insert(0, str(Path(__file__).resolve().parent))

from shards import OUTSIDE  # noqa: E402

SUITE_LIMIT_S = 20 * 60
START_TO_WORKSPACE_LIMIT_MS = 10_000


def marks(out: Path) -> dict[tuple[str, str], int]:
    found: dict[tuple[str, str], int] = {}
    path = out / "marks.jsonl"
    if not path.exists():
        return found
    for line in path.read_text().splitlines():
        try:
            mark = json.loads(line)
        except json.JSONDecodeError:
            continue
        found[(mark.get("flow") or "", mark.get("name") or "")] = int(mark["at"])
    return found


def span(found: dict[tuple[str, str], int], flow: str, start: str, end: str) -> int | None:
    if (flow, start) in found and (flow, end) in found:
        return found[(flow, end)] - found[(flow, start)]
    return None


def results(out: Path) -> list[list[str]]:
    path = out / "results.tsv"
    if not path.exists():
        return []
    return [line.split("\t") for line in path.read_text().splitlines()[1:] if line]


def flow_rows(out: Path, prefix: str = "") -> list[str]:
    rows = []
    for flow, result, seconds in results(out):
        shots = sorted(p.name for p in (out / flow).glob("*.png")) if (out / flow).is_dir() else []
        rows.append(f"| {prefix}{flow} | {result} | {seconds} | {', '.join(shots) or 'none'} |")
    return rows


def wall_line(label: str, suite_s: int) -> str:
    verdict = "PASS" if suite_s < SUITE_LIMIT_S else "FAIL"
    return f"- {label} wall time: {suite_s} s ({verdict}, limit {SUITE_LIMIT_S} s)."


def merged(dirs: list[Path]) -> None:
    lines = ["## Android E2E", "", "| Flow | Result | Seconds | Screenshots |", "| --- | --- | --- | --- |"]
    found: dict[tuple[str, str], int] = {}
    walls = []
    failed = False
    notes = []
    for out in dirs:
        rows = flow_rows(out, prefix=f"{out.name} / ")
        # The suite writes its time last: without it the job was cut, and the flows after the last row did not run.
        finished = (out / "suite-seconds.txt").exists()
        good = bool(rows) and finished and all(r[1] == "PASS" for r in results(out))
        service = OUTSIDE.get(out.name.removeprefix("shard-"))
        if service and rows and not good:
            notes.append(
                f"{out.name} did not pass. It needs {service}, so it does not fail this round. "
                f"Look before you release: `push service response` in its server.log says whether the "
                f"message left the computer, and its failure screenshot what the phone showed."
            )
        elif not good:
            failed = True
        if not rows:
            lines.append(f"| {out.name} | NO RESULTS | 0 | none |")
        lines += rows
        if rows and not finished:
            lines.append(f"| {out.name} / the flows after these | DID NOT RUN | 0 | none |")
        found.update(marks(out))
        seconds = out / "suite-seconds.txt"
        walls.append(wall_line(f"{out.name} flow", int(seconds.read_text())) if seconds.exists() else f"- {out.name}: did not finish.")
    for note in notes:
        lines += ["", f"> **Note:** {note}"]
        print(f"::warning::{note}", file=sys.stderr)
    lines += ["", "### Timers", ""] + walls
    timers(lines, found)
    print("\n".join(lines))
    sys.exit(1 if failed else 0)


def main() -> None:
    if sys.argv[1] == "--shards":
        merged([Path(p) for p in sys.argv[2:]])
    out = Path(sys.argv[1])
    lines = ["## Android E2E", "", "| Flow | Result | Seconds | Screenshots |", "| --- | --- | --- | --- |"]
    lines += flow_rows(out)
    lines += ["", "### Timers", "", wall_line("Flow suite", int(sys.argv[2]))]
    timers(lines, marks(out))
    print("\n".join(lines))


def timers(lines: list[str], found: dict[tuple[str, str], int]) -> None:
    cold = span(found, "pair", "cold-start", "workspace")
    if cold is not None:
        verdict = "PASS" if cold < START_TO_WORKSPACE_LIMIT_MS else "FAIL"
        lines.append(f"- App start to workspace (paired app, cold start): {cold} ms ({verdict}, limit {START_TO_WORKSPACE_LIMIT_MS} ms).")
    else:
        lines.append("- App start to workspace: not measured (the pair flow did not record both marks).")
    paired = span(found, "pair", "pair-submit", "paired")
    if paired is not None:
        lines.append(f"- Pairing submit to the connected screen: {paired} ms.")


if __name__ == "__main__":
    main()
