#!/usr/bin/env python3
"""privacy.py Troupe.app: is the privacy file in the built app, and does it name every kind of call Apple wants a reason for?

Apple reads the program for these calls and refuses an app that does not name them. The lists are those of
https://developer.apple.com/documentation/bundleresources/describing-use-of-required-reason-api
"""
import pathlib
import plistlib
import subprocess
import sys

KIND = "NSPrivacyAccessedAPICategory"
# What a program links to.
CALLS = {
    "FileTimestamp": {
        "_stat", "_fstat", "_lstat", "_fstatat", "_getattrlist", "_fgetattrlist", "_getattrlistat", "_getattrlistbulk",
        "_NSFileCreationDate", "_NSFileModificationDate", "_NSURLContentModificationDateKey", "_NSURLCreationDateKey",
    },
    "SystemBootTime": {"_mach_absolute_time"},
    # The first three are of both kinds, since they answer both questions. Only a person can tell which one was asked.
    "DiskSpace": {
        "_getattrlist", "_fgetattrlist", "_getattrlistat",
        "_statfs", "_fstatfs", "_statvfs", "_fstatvfs", "_NSFileSystemFreeSize", "_NSFileSystemSize",
        "_NSURLVolumeAvailableCapacityKey", "_NSURLVolumeAvailableCapacityForImportantUsageKey",
        "_NSURLVolumeAvailableCapacityForOpportunisticUsageKey", "_NSURLVolumeTotalCapacityKey",
    },
    "UserDefaults": {"_OBJC_CLASS_$_NSUserDefaults"},
}
# What it asks an object for: only the name is in the program.
MESSAGES = {"FileTimestamp": {"fileModificationDate"}, "SystemBootTime": {"systemUptime"}, "ActiveKeyboards": {"activeInputModes"}}
MACH_O = b"\xcf\xfa\xed\xfe"


def lines(*command):
    return set(subprocess.run(command, check=True, capture_output=True, text=True).stdout.split("\n"))


def programs(app):
    for path in sorted(app.rglob("*")):
        if path.is_file() and not path.is_symlink():
            with path.open("rb") as file:
                if file.read(4) == MACH_O:
                    yield path


def main():
    app = pathlib.Path(sys.argv[1])
    file = app / "PrivacyInfo.xcprivacy"
    if not file.is_file():
        sys.exit(f"::error::{file} is not in the app")
    given = {
        one["NSPrivacyAccessedAPIType"].removeprefix(KIND): one["NSPrivacyAccessedAPITypeReasons"]
        for one in plistlib.loads(file.read_bytes())["NSPrivacyAccessedAPITypes"]
    }
    found_programs = list(programs(app))
    if not found_programs:
        sys.exit(f"::error::{app} holds no program to read")
    used = {}
    for path in found_programs:
        linked, words = lines("nm", "-u", "-j", str(path)), lines("strings", "-a", str(path))
        for names, found in ((CALLS, linked), (MESSAGES, words)):
            for kind, wanted in names.items():
                used.setdefault(kind, set()).update(f"{path.name}: {name}" for name in wanted & found)
    for kind in sorted(set(used) | set(given)):
        print(f"{kind}: reasons {given.get(kind, 'none')}, calls {sorted(used.get(kind, ())) or 'none'}")
    missing = sorted(kind for kind, calls in used.items() if calls and not given.get(kind))
    if missing:
        sys.exit(f"::error::PrivacyInfo.xcprivacy gives no reason for {', '.join(missing)}")


if __name__ == "__main__":
    main()
