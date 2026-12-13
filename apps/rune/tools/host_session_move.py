#!/usr/bin/env python3
"""Move `State` fields into `HostSession` (the per-computer half of the app state).

    python apps/rune/tools/host_session_move.py move FIELD [FIELD ...]

moves each field's declaration (with its doc comment) from `State` in
`crates/app/src/lib.rs` to `HostSession` in `crates/app/src/host_session.rs`,
and its initializer from `State::default()` into the `session: HostSession {`
block there. While `State` derefs to `HostSession`, call sites keep compiling.

    python apps/rune/tools/host_session_move.py rewrite [--max N]

rewrites `self.FIELD`, `s.FIELD` and `state.FIELD` to `….session.FIELD` for
every `HostSession` field, in at most N files (sorted by path), so the explicit
paths land in PRs of reviewable size.

    python apps/rune/tools/host_session_move.py fix [cargo check args]
    python apps/rune/tools/host_session_move.py fix --raw [exact cargo check args]

(`fix` always reads JSON diagnostics, so any `--message-format` it is given is
dropped.)

then lets `cargo check` finish: `.session.` on a receiver that is not `State`
is undone, and a field reached through another name gains `session.`.
Every step is a no-op when rerun.
"""

import pathlib
import re
import sys


def read(path):
    return path.read_bytes().decode("utf-8")


def write(path, text):
    path.write_bytes(text.encode("utf-8"))

RUNE = pathlib.Path(__file__).resolve().parent.parent
APP = RUNE / "crates" / "app" / "src"
LIB = APP / "lib.rs"
SESSION = APP / "host_session.rs"
RECEIVERS = ("self", "s", "state")


def block(lines, start_pat, indent):
    """Index of the line matching `start_pat` and of its closing line at `indent`."""
    start = next(i for i, line in enumerate(lines) if re.match(start_pat, line))
    end = next(i for i in range(start + 1, len(lines)) if lines[i].startswith(indent + "}"))
    return start, end


def take_decl(lines, field):
    start, end = block(lines, r"^pub struct State \{", "")
    pat = re.compile(rf"^\s*pub(\(crate\))?\s+{field}\s*:")
    for i in range(start + 1, end):
        if pat.match(lines[i]):
            j = i
            while lines[j - 1].strip().startswith("///"):
                j -= 1
            taken = lines[j : i + 1]
            del lines[j : i + 1]
            return taken
    return None


def take_init(lines, field):
    start, end = block(lines, r"^\s*let mut state = State \{", "        ")
    pat = re.compile(rf"^            {field}(\s*:|,)")
    for i in range(start + 1, end):
        if pat.match(lines[i]):
            depth, j = 0, i
            while True:
                depth += sum(lines[j].count(c) for c in "([{") - sum(lines[j].count(c) for c in ")]}")
                if depth <= 0 and lines[j].rstrip().endswith(","):
                    break
                j += 1
            taken = lines[i : j + 1]
            del lines[i : j + 1]
            return taken
    raise SystemExit(f"no initializer for `{field}` in State::default()")


def move(fields):
    lib = read(LIB).split("\n")
    session = read(SESSION).split("\n")
    moved = []
    for field in fields:
        decl = take_decl(lib, field)
        if decl is None:
            print(f"skip {field}: not a State field (already moved?)")
            continue
        init = take_init(lib, field)
        _, s_end = block(session, r"^pub struct HostSession \{", "")
        session[s_end:s_end] = decl
        _, i_end = block(lib, r"^\s*session: HostSession \{", "            ")
        lib[i_end:i_end] = ["    " + line if line else line for line in init]
        moved.append(field)
    write(LIB, "\n".join(lib))
    write(SESSION, "\n".join(session))
    print(f"moved {', '.join(moved) or 'nothing'}")


def session_fields():
    lines = read(SESSION).split("\n")
    start, end = block(lines, r"^pub struct HostSession \{", "")
    pat = re.compile(r"^\s*pub(?:\(crate\))?\s+(\w+)\s*:")
    return [m.group(1) for line in lines[start + 1 : end] if (m := pat.match(line))]


def rewrite(max_files):
    names = "|".join(session_fields())
    pat = re.compile(rf"\b({'|'.join(RECEIVERS)})\.({names})\b(?!\s*\()")
    touched = []
    for path in sorted((RUNE / "crates").rglob("*.rs")):
        if path == SESSION or len(touched) >= max_files:
            continue
        text = read(path)
        new = pat.sub(r"\1.session.\2", text)
        if new != text:
            write(path, new)
            touched.append(path)
    print(f"rewrote accesses in {len(touched)} files")


STATE_TYPE = re.compile(r"no field `(\w+)` on type `&?('\w+ )?(mut )?(crate::)?State`")
NOT_STATE = re.compile(r"no field `session` on type")
BORROW = {"E0499", "E0502", "E0503", "E0505", "E0506"}


def explicit_on_lines(path, lines):
    """Rewrite moved-field accesses on `lines` (1-based) to explicit
    `….session.FIELD` paths, so the borrow checker sees disjoint fields."""
    names = "|".join(session_fields())
    pat = re.compile(rf"\b({'|'.join(RECEIVERS)})\.({names})\b(?!\s*\()")
    text = read(path).split("\n")
    for n in lines:
        text[n - 1] = pat.sub(r"\1.session.\2", text[n - 1])
    new = "\n".join(text)
    if new != read(path):
        write(path, new)
        return True
    return False


def diagnostics(extra):
    import json
    import subprocess

    raw = extra[:1] == ["--raw"]
    args = extra[1:] if raw else extra
    # The JSON format is always set here, so a format the caller passes is dropped
    # rather than handed to cargo twice.
    kept = []
    skip = False
    for arg in args:
        if skip:
            skip = False
        elif arg == "--message-format":
            skip = True
        elif not arg.startswith("--message-format="):
            kept.append(arg)
    base = ["cargo", "check"] if raw else ["cargo", "check", "--workspace", "--tests"]
    cmd = [*base, "--message-format=json", *kept]
    run = subprocess.run(cmd, cwd=RUNE, capture_output=True, text=True, encoding="utf-8")
    seen = False
    for line in run.stdout.splitlines():
        try:
            msg = json.loads(line)
        except ValueError:
            continue
        if msg.get("reason") == "compiler-message":
            seen = seen or msg["message"]["level"] == "error"
            yield msg["message"]
    if run.returncode and not seen:
        raise SystemExit("cargo check failed before compiling the app:\n" + run.stderr[-2000:])


def fix(extra):
    """Let the compiler finish the move: `.session.` on a non-State receiver is
    undone, a moved field reached through another name gains `session.`, and
    the lines of a borrow conflict the `Deref` causes get explicit paths."""
    fields = set(session_fields())
    while True:
        edits = {}
        borrows = {}
        errors = 0
        for m in diagnostics(extra):
            if m["level"] != "error":
                continue
            errors += 1
            span = next((s for s in m["spans"] if s["is_primary"]), None)
            if span is None:
                continue
            path = (RUNE / span["file_name"]).resolve()
            if (m.get("code") or {}).get("code") in BORROW:
                lines = borrows.setdefault(path, set())
                for sp in m["spans"]:
                    lines.update(range(sp["line_start"], sp["line_end"] + 1))
            elif NOT_STATE.search(m["message"]):
                edits.setdefault(path, set()).add(("drop", span["byte_start"]))
            elif (hit := STATE_TYPE.search(m["message"])) and hit.group(1) in fields:
                edits.setdefault(path, set()).add(("add", span["byte_start"]))
        if borrows:
            done = sum(explicit_on_lines(path, lines) for path, lines in borrows.items())
            if done:
                print(f"fix: explicit paths for borrow conflicts in {done} files")
                continue
        if not edits:
            print(f"fix: {errors} errors left that need a person")
            return
        changed = 0
        for path, spots in edits.items():
            data = path.read_bytes()
            before = data
            for kind, at in sorted(spots, key=lambda e: -e[1]):
                if kind == "drop" and data[at : at + 8] == b"session.":
                    data = data[:at] + data[at + 8 :]
                elif kind == "add":
                    data = data[:at] + b"session." + data[at:]
            if data != before:
                path.write_bytes(data)
                changed += 1
        if not changed:
            print(f"fix: {errors} errors left that need a person")
            return
        print(f"fix: edited {sum(len(s) for s in edits.values())} spots in {len(edits)} files")


if __name__ == "__main__":
    if len(sys.argv) < 2:
        raise SystemExit(__doc__)
    cmd, rest = sys.argv[1], sys.argv[2:]
    if cmd == "move":
        move(rest)
    elif cmd == "rewrite":
        rewrite(int(rest[1]) if rest[:1] == ["--max"] else 10**9)
    elif cmd == "fix":
        fix(rest)
    else:
        raise SystemExit(__doc__)
