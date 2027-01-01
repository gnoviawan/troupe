#!/usr/bin/env python3
"""Names each tap whose finger the simulator lost: lost_finger.py <log of backboardd> <touches.log>

XCTest attaches a new touch device for every tap. backboardd, which hands out the touches, can take its first event
before it knows the device. Then it keeps the finger twice, skips the "up", and cancels the touch once the device is
gone. Prints a tap only if all of that is in the log of its own device and the app got that touch as cancelled.
"""
import re
import sys

LINE = re.compile(r"(\d{4}-\d\d-\d\d [\d:.]+) +\S+ +\w+\[.*?\] \[[\w.]+:\w+\] (.*)")
DEVICE = re.compile(r"(?:senderID: 0x|\(sender |\bid:0x)([0-9A-Fa-f]+)")
TOUCH = re.compile(r"(down|up|cancelled) at (-?\d+,-?\d+),")


def lines(path: str) -> list[tuple[str, str]]:
    with open(path, errors="replace") as log:
        return [found.groups() for found in map(LINE.match, log) if found]


def lost(system: list[tuple[str, str]], app: list[tuple[str, str]]) -> list[str]:
    # A device has the lines from the first that names it until the first of the next one.
    devices: dict[str, list[tuple[str, str]]] = {}
    own: list[tuple[str, str]] = []
    for line in system:
        named = DEVICE.search(line[1])
        if named:
            own = devices.setdefault(named[1].upper(), [])
        own.append(line)
    starts = [own[0][0] for own in devices.values()] + ["9999"]

    found = []
    for own, start, end in zip(devices.values(), starts, starts[1:]):
        states = {state for _, text in own for state in re.findall(r"^init: <BKDirectTouchState: (\w+)", text)}
        gone = [at for at, text in own if "digitizer did disappear" in text and "; touching;" in text]
        marks = [any(mark in text for _, text in own) for mark in ("*** unknown digitizer", "didn't see a previous touch down")]
        touches = [(at, *TOUCH.search(text).groups()) for at, text in app if start <= at < end and TOUCH.search(text)]
        if all(marks) and len(states) == 2 and len(gone) == 1 and [what for _, what, _ in touches] == ["down", "cancelled"] and touches[1][0] >= gone[0]:
            found.append(f"{touches[0][2]} at {touches[0][0][11:]}")
    return found


if __name__ == "__main__":
    for tap in lost(lines(sys.argv[1]), lines(sys.argv[2])):
        print(tap)
