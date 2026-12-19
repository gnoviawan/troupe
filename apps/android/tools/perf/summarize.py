"""Markdown summary of macrobenchmark JSON results: None vs Partial (baseline profile).

Usage: python3 -I summarize.py results/*-benchmarkData.json >> "$GITHUB_STEP_SUMMARY"

Benchmarks come in pairs named <journey>None and <journey>Partial. Startup reports
timeToInitialDisplayMs (median, min, max); frame benchmarks report frameDurationCpuMs and
frameOverrunMs percentiles over every frame of every iteration.
"""

import json
import os
import sys

MODES = ("None", "Partial")
FRAME_METRICS = ("frameDurationCpuMs", "frameOverrunMs")
PERCENTILES = ("P50", "P90", "P99")


def load(paths):
    benchmarks = []
    context = {}
    for path in paths:
        if not os.path.isfile(path):
            continue
        with open(path, encoding="utf-8") as handle:
            data = json.load(handle)
        context = data.get("context", context)
        benchmarks.extend(data.get("benchmarks", []))
    return context, benchmarks


def split(name):
    for mode in MODES:
        if name.endswith(mode):
            return name[: -len(mode)], mode
    return name, ""


def fmt(value):
    return "–" if value is None else f"{value:.1f}"


def delta(base, other):
    if base in (None, 0) or other is None:
        return "–"
    return f"{(other - base) / base * 100:+.0f}%"


def main(paths):
    context, benchmarks = load(paths)
    print("## Android macrobenchmarks")
    print()
    if not benchmarks:
        print("No results: the benchmark run failed before writing JSON.")
        return
    build = context.get("build", {})
    device = " ".join(str(build.get(key, "")) for key in ("brand", "model")).strip() or "emulator"
    print(f"Device: {device}, API {build.get('version', {}).get('sdk', '?')}.")
    print()
    print(
        "Emulator numbers are noisy (software GPU, shared CI host). Read them as relative "
        "baselines: None against Partial in one run, and one run against the next. They are "
        "not phone timings."
    )
    print()

    journeys = {}
    for bench in benchmarks:
        journey, mode = split(bench.get("name", "?"))
        journeys.setdefault(journey, {})[mode] = bench

    print("| Journey | Metric | None | Partial (baseline profile) | Change |")
    print("| --- | --- | ---: | ---: | ---: |")
    for journey in sorted(journeys):
        modes = journeys[journey]
        none, partial = modes.get("None", {}), modes.get("Partial", {})
        startup = (none.get("metrics") or {}).get("timeToInitialDisplayMs") or (partial.get("metrics") or {}).get(
            "timeToInitialDisplayMs"
        )
        if startup is not None:
            for stat in ("median", "minimum", "maximum"):
                a = ((none.get("metrics") or {}).get("timeToInitialDisplayMs") or {}).get(stat)
                b = ((partial.get("metrics") or {}).get("timeToInitialDisplayMs") or {}).get(stat)
                print(f"| {journey} | timeToInitialDisplayMs {stat} | {fmt(a)} | {fmt(b)} | {delta(a, b)} |")
        for metric in FRAME_METRICS:
            a_all = (none.get("sampledMetrics") or {}).get(metric)
            b_all = (partial.get("sampledMetrics") or {}).get(metric)
            if a_all is None and b_all is None:
                continue
            for pct in PERCENTILES:
                a = (a_all or {}).get(pct)
                b = (b_all or {}).get(pct)
                print(f"| {journey} | {metric} {pct} | {fmt(a)} | {fmt(b)} | {delta(a, b)} |")
            frames_a = sum(len(run) for run in (a_all or {}).get("runs", []))
            frames_b = sum(len(run) for run in (b_all or {}).get("runs", []))
            if metric == FRAME_METRICS[0]:
                print(f"| {journey} | frames measured | {frames_a} | {frames_b} | |")


if __name__ == "__main__":
    main(sys.argv[1:])
