"""Job summary for the Android E2E suite: one row per flow, the suite timer and the
start-to-workspace timer from the marks the flows record through the fixture.

    python3 -I summarize.py <out-dir> <suite-seconds>
"""

import json
import sys
from pathlib import Path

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


def main() -> None:
    out = Path(sys.argv[1])
    suite_s = int(sys.argv[2])
    rows = [line.split("\t") for line in (out / "results.tsv").read_text().splitlines()[1:] if line]
    lines = ["## Android E2E", "", "| Flow | Result | Seconds | Screenshots |", "| --- | --- | --- | --- |"]
    for flow, result, seconds in rows:
        shots = sorted(p.name for p in (out / flow).glob("*.png")) if (out / flow).is_dir() else []
        lines.append(f"| {flow} | {result} | {seconds} | {', '.join(shots) or 'none'} |")
    found = marks(out)
    lines += ["", "### Timers", ""]
    verdict = "PASS" if suite_s < SUITE_LIMIT_S else "FAIL"
    lines.append(f"- Flow suite wall time: {suite_s} s ({verdict}, limit {SUITE_LIMIT_S} s).")
    cold = span(found, "pair", "cold-start", "workspace")
    if cold is not None:
        verdict = "PASS" if cold < START_TO_WORKSPACE_LIMIT_MS else "FAIL"
        lines.append(f"- App start to workspace (paired app, cold start): {cold} ms ({verdict}, limit {START_TO_WORKSPACE_LIMIT_MS} ms).")
    else:
        lines.append("- App start to workspace: not measured (the pair flow did not record both marks).")
    paired = span(found, "pair", "pair-submit", "paired")
    if paired is not None:
        lines.append(f"- Pairing submit to workspace: {paired} ms.")
    print("\n".join(lines))


if __name__ == "__main__":
    main()
