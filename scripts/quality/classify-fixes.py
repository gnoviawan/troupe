"""Classify fix commits for docs/quality/bug-catalog.md (#3012).

Usage: python3 -I scripts/quality/classify-fixes.py [REV] [--out PATH]
REV defaults to origin/dev and PATH to docs/quality/bug-catalog.md. Non-merge
commits whose subject starts with "fix" are classified by the paths they
touch; every row is reviewed by hand after. Hand-filled Status, Property and
Test cells already in PATH are kept, matched by commit hash.
"""
import sys, re, collections, subprocess, os

args = sys.argv[1:]
out_path = "docs/quality/bug-catalog.md"
if "--out" in args:
    i = args.index("--out"); out_path = args[i + 1]; del args[i:i + 2]
rev = args[0] if args else "origin/dev"

ROW = re.compile(r"^\| `([0-9a-f]+)` \|")
def split_cells(line):
    return [c.strip() for c in re.split(r"(?<!\\)\|", line.strip())[1:-1]]

kept = {}
if os.path.exists(out_path):
    for line in open(out_path, encoding="utf-8"):
        m = ROW.match(line)
        if not m: continue
        cells = split_cells(line)
        if len(cells) != 9:
            raise SystemExit(f"{out_path}: row {m.group(1)} has {len(cells)} cells, not 9. "
                             "Write a literal '|' in a hand-filled cell as '\\|'. Nothing was written.")
        # Keys are nine characters, like the generated ones, whatever length the file holds.
        kept[m.group(1)[:9]] = (cells[5], cells[6], cells[7])
def git(*args):
    return subprocess.run(["git", *args], capture_output=True, check=True).stdout.decode("utf-8", "surrogateescape")

# Full hashes cut to 9 characters: `--short` and `--abbrev` only set a minimum length.
head = git("rev-parse", rev).strip()[:9]

def commits():
    # One header line per commit (%s holds no newline); paths come per commit from diff-tree,
    # NUL-separated so they are never quoted, with renames off so both paths of a move count.
    for line in git("log", rev, "--no-merges", "--date=short", "--format=%H%x09%ad%x09%s").splitlines():
        full, d, s = line.split("\t", 2)
        if not s.lower().startswith("fix"):
            continue
        out = git("diff-tree", "--root", "--no-commit-id", "-r", "--no-renames", "--name-only", "-z", full)
        yield [full[:9], d, s, [path for path in out.split("\0") if path]]

def md(text):
    """Render text literally inside a Markdown table cell."""
    for ch, rep in (("\\", "\\\\"), ("[", "\\["), ("]", "\\]"), ("~", "\\~"), ("&", "&amp;"), ("<", "&lt;"), (">", "&gt;"), ("|", "\\|"), ("`", "\\`"), ("*", "\\*"), ("_", "\\_")):
        text = text.replace(ch, rep)
    return text

rows=[]
for h,d,s,files in commits():
    if not s.lower().startswith("fix"): continue
    m=re.match(r"fix(?:\(([^)]*)\))?!?:\s*(.*)",s,re.I)
    area=(m.group(1) if m and m.group(1) else "-")
    pr=re.search(r"\(#(\d+)\)\s*$",s)
    def all_(p): return files and all(p(x) for x in files)
    is_test=lambda x: re.search(r"(_tests?\.rs|/tests?\.rs|/tests/|\.test\.tsx?$|\.spec\.tsx?$|__tests__/)",x)
    prod=[x for x in files if not is_test(x)]
    surv=lambda x: re.match(r"(src-tauri/|apps/rune/|crates/)",x) and x.endswith(".rs")
    if not files: cls,reason="skipped","no files"
    elif all_(lambda x: x.startswith(".github/") or x.startswith("scripts/ci")): cls,reason="skipped","CI only"
    elif all_(lambda x: x.endswith((".md",".mdx")) or x.startswith("docs/")): cls,reason="skipped","docs only"
    elif all_(lambda x: x.startswith("landing/")): cls,reason="skipped","landing (out of scope)"
    elif all_(lambda x: x.endswith(".css")): cls,reason="skipped","CSS only"
    elif any(surv(x) for x in prod): cls,reason="in scope","Rust in code that survives"
    elif all_(lambda x: x.startswith(("tools/","scripts/"))): cls,reason="skipped","tooling/scripts only"
    elif any(x.startswith(("src/renderer/","src/shared/")) for x in files) and all_(lambda x: x.startswith(("src/renderer/","src/shared/")) or is_test(x) or x.endswith(".md")): cls,reason="needs Rune check","renderer only: test only if Rune has the same logic"
    else: cls,reason="needs review","mixed or unrecognized paths"
    rows.append((h,d,pr.group(1) if pr else "",area,cls,reason,s,len(files)))
c=collections.Counter(r[4] for r in rows)
out=[]
out.append("# Bug catalog\n")
out.append(f"One row per non-merge commit on `dev` whose subject starts with `fix`, as of `{head}` ({len(rows)} commits). Tracked by #3012 (epic #3016).\n")
out.append("Rows were first classified by which paths each commit touched (`scripts/quality/classify-fixes.py`). Every row is reviewed by hand before its status becomes final.\n")
out.append("## Status values\n")
out.append("- **in scope / todo**: needs a property test")
out.append("- **tested**: the test exists, and fails without the fix")
out.append("- **read**: the rule holds in Rune and a test names it, checked by reading the code only")
out.append("- **no property**: there's nothing to state as a property; the reason is given")
out.append("- **skipped**: out of scope; the reason is given")
out.append("- **needs Rune check**: a renderer-only fix; it's in scope only if `apps/rune/crates/model` has the same logic")
out.append("- **needs review**: the path-based classification wasn't enough")
out.append("- **partial**: one part of the fix is tested (the Test cell names it); the rest is still todo in the unit noted in the Property cell\n")
out.append("Status, Property and Test are filled in by hand. Rerunning the script keeps them.\n")
# Rows are keyed by nine characters, so two commits sharing them would share hand-filled cells.
clash = sorted(h for h,count in collections.Counter(r[0] for r in rows).items() if count > 1)
if clash:
    raise SystemExit(f"{len(clash)} nine-character ids are shared by more than one commit: {', '.join(clash)}. "
                     "Lengthen the id in commits() and the catalog. Nothing was written.")
final=[]
for h,d,pr,area,cls,reason,s,n in rows:
    st="todo" if cls in("in scope","needs Rune check","needs review") else reason
    prop=test=""
    if h in kept:
        k_st,k_prop,k_test=kept[h]
        if k_prop or k_test or k_st!=st: st,prop,test=k_st,k_prop,k_test
    final.append((h,d,pr,area,cls,st,prop,test,s))
# A hand-filled row this revision doesn't produce would be dropped on write: refuse instead.
# Statuses the generator writes itself; any other status was set by hand.
GENERATED = {"todo", "CI only", "docs only", "landing (out of scope)", "CSS only", "tooling/scripts only", "no files"}
listed = {r[0] for r in final}
lost = sorted(h for h,(k_st,k_prop,k_test) in kept.items() if h not in listed and (k_prop or k_test or k_st not in GENERATED))
if lost:
    raise SystemExit(f"{out_path}: {len(lost)} hand-filled rows are not in {rev}'s history: {', '.join(lost)}. "
                     "Regenerate from a revision that contains them. Nothing was written.")
out.append("## Totals\n")
for k in ["in scope","needs Rune check","needs review","skipped"]: out.append(f"- {k}: {c.get(k,0)}")
sk=collections.Counter(r[5] for r in rows if r[4]=="skipped")
for k,v in sk.most_common(): out.append(f"  - skipped, {k}: {v}")
progress=collections.Counter(r[5].split(":")[0] for r in final if r[4]!="skipped")
out.append("\nProgress on rows that aren't skipped: " + ", ".join(f"{k} {v}" for k,v in sorted(progress.items())) + ".")
out.append("\n## Rows\n")
out.append("| Commit | Date | PR | Area | Class | Status | Property | Test | Subject |")
out.append("|---|---|---|---|---|---|---|---|---|")
for h,d,pr,area,cls,st,prop,test,s in final:
    out.append(f"| `{h}` | {d} | {('#'+pr) if pr else ''} | {md(area)} | {cls} | {st} | {prop} | {test} | {md(s)} |")
with open(out_path, "w", encoding="utf-8") as f:
    f.write("\n".join(out) + "\n")
print(f"wrote {out_path}: {len(final)} rows", file=sys.stderr)
