"""Times simulator launch to the first frame with project rows, five interleaved runs per variant.

Each run terminates the app, deletes its launch marker, takes the host wall clock, runs
`simctl launch`, then polls for Documents/launch-marker.txt, which the app writes with its own
wall clock at its first frame with rows (shared/.../LaunchMarker.kt). The simulator shares the
Mac's clock, so marker minus start is launch-to-first-list. The first launch after install is
reported apart, as it also pays for dyld closure building and first file reads.

Both apps also write Documents/process-start.txt with the kernel's start time for their process
(iosApp/Shared/ProcessStart.swift). Marker minus process start is the in-app part of launch,
from exec to the first list frame, without the simctl and launchd overhead in front of it.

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
    documents = os.path.join(simctl("get_app_container", UDID, bundle, "data"), "Documents")
    marker = os.path.join(documents, "launch-marker.txt")
    process_start = os.path.join(documents, "process-start.txt")
    for path in (marker, process_start):
        if os.path.exists(path):
            os.remove(path)
    time.sleep(1.5)
    start = time.time()
    simctl("launch", UDID, bundle)
    spawned = time.time()
    while time.time() < start + 30:
        if os.path.exists(marker):
            fields = open(marker).read().split()
            if fields:
                frame = float(fields[0])
                result = {
                    "variant": variant,
                    "first_list_ms": round((frame - start) * 1000, 1),
                    "simctl_launch_returned_ms": round((spawned - start) * 1000, 1),
                }
                if os.path.exists(process_start):
                    started = float(open(process_start).read().split()[0])
                    result["process_start_ms"] = round((started - start) * 1000, 1)
                    result["exec_to_first_list_ms"] = round((frame - started) * 1000, 1)
                return result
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
    in_app = [r["exec_to_first_list_ms"] for r in runs if r["variant"] == v and "exec_to_first_list_ms" in r]
    summary[v] = {
        "runs_ms": times,
        "median_ms": statistics.median(times),
        "mean_ms": round(statistics.mean(times), 1),
        "min_ms": min(times),
        "max_ms": max(times),
        "first_after_install_ms": first[v]["first_list_ms"],
        "exec_to_first_list_runs_ms": in_app,
        "exec_to_first_list_median_ms": statistics.median(in_app) if in_app else None,
    }
json.dump({"first_after_install": first, "runs": runs, "summary": summary}, open(OUT, "w"), indent=2)
for v, s in summary.items():
    print(f"variant {v}: median {s['median_ms']} ms, runs {s['runs_ms']}, first after install {s['first_after_install_ms']} ms")
    print(f"variant {v}: exec to first list median {s['exec_to_first_list_median_ms']} ms, runs {s['exec_to_first_list_runs_ms']}")
