"""Times simulator launch to the first frame with project rows, five interleaved runs per variant.

Each run terminates the app, deletes its launch marker, takes the host wall clock, runs
`simctl launch`, then polls for Documents/launch-marker.txt, which the app writes with its own
wall clock at its first frame with rows (shared/.../LaunchMarker.kt). The simulator shares the
Mac's clock, so marker minus start is launch-to-first-list. The first launch after install is
reported apart, as it also pays for dyld closure building and first file reads.

Usage: launch_times.py <udid> <out.json>
"""
import json
import os
import statistics
import subprocess
import sys
import time

UDID, OUT = sys.argv[1], sys.argv[2]
APPS = {"A": "dev.usetroupe.spike.a", "B": "dev.usetroupe.spike.b"}
RUNS = 5


def simctl(*args: str, check: bool = True) -> str:
    return subprocess.run(["xcrun", "simctl", *args], check=check, capture_output=True, text=True).stdout.strip()


def launch(variant: str) -> dict:
    bundle = APPS[variant]
    simctl("terminate", UDID, bundle, check=False)
    marker = os.path.join(simctl("get_app_container", UDID, bundle, "data"), "Documents", "launch-marker.txt")
    if os.path.exists(marker):
        os.remove(marker)
    time.sleep(1.5)
    start = time.time()
    simctl("launch", UDID, bundle)
    spawned = time.time()
    while time.time() < start + 30:
        if os.path.exists(marker):
            fields = open(marker).read().split()
            if fields:
                return {
                    "variant": variant,
                    "first_list_ms": round((float(fields[0]) - start) * 1000, 1),
                    "simctl_launch_returned_ms": round((spawned - start) * 1000, 1),
                }
        time.sleep(0.005)
    raise SystemExit(f"variant {variant}: no launch marker within 30 s")


first = {v: launch(v) for v in APPS}
runs = []
for i in range(RUNS):
    for v in (("A", "B") if i % 2 == 0 else ("B", "A")):
        result = launch(v)
        result["round"] = i + 1
        runs.append(result)
        print(json.dumps(result), flush=True)
for bundle in APPS.values():
    simctl("terminate", UDID, bundle, check=False)

summary = {}
for v in APPS:
    times = [r["first_list_ms"] for r in runs if r["variant"] == v]
    summary[v] = {
        "runs_ms": times,
        "median_ms": statistics.median(times),
        "mean_ms": round(statistics.mean(times), 1),
        "min_ms": min(times),
        "max_ms": max(times),
        "first_after_install_ms": first[v]["first_list_ms"],
    }
json.dump({"first_after_install": first, "runs": runs, "summary": summary}, open(OUT, "w"), indent=2)
for v, s in summary.items():
    print(f"variant {v}: median {s['median_ms']} ms, runs {s['runs_ms']}, first after install {s['first_after_install_ms']} ms")
