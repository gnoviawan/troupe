"""Creates and boots a fresh iPhone simulator on the newest iOS runtime; prints its UDID."""
import json
import subprocess
import sys


def simctl(*args: str) -> str:
    return subprocess.run(["xcrun", "simctl", *args], check=True, capture_output=True, text=True).stdout.strip()


def version(runtime: dict) -> tuple:
    return tuple(int(part) for part in runtime["version"].split("."))


runtimes = [
    r for r in json.loads(simctl("list", "runtimes", "-j"))["runtimes"]
    if r.get("isAvailable") and r["identifier"].startswith("com.apple.CoreSimulator.SimRuntime.iOS")
]
runtime = max(runtimes, key=version)
iphones = [t for t in runtime.get("supportedDeviceTypes", []) if t.get("productFamily") == "iPhone"]
preferred = (
    [t for t in iphones if t["name"] == "iPhone 16 Pro"]
    or [t for t in iphones if t["name"].endswith(" Pro")]
    or iphones
)
device = preferred[-1]
udid = simctl("create", "K0 spike", device["identifier"], runtime["identifier"])
simctl("boot", udid)
simctl("bootstatus", udid, "-b")
print(f"{device['name']} on iOS {runtime['version']} ({udid})", file=sys.stderr)
print(udid)
