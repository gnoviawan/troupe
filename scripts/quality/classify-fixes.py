"""Classify fix commits for docs/quality/bug-catalog.md (#3012).

Usage: python3 -I scripts/quality/classify-fixes.py [REV] > docs/quality/bug-catalog.md
REV defaults to origin/dev. Non-merge commits whose subject starts with "fix"
are classified by the paths they touch; every row is reviewed by hand after.
"""
import sys, re, collections, subprocess

rev = sys.argv[1] if len(sys.argv) > 1 else "origin/dev"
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
out.append("- **no property**: there's nothing to state as a property; the reason is given")
out.append("- **skipped**: out of scope; the reason is given")
out.append("- **needs Rune check**: a renderer-only fix; it's in scope only if `apps/rune/crates/model` has the same logic")
out.append("- **needs review**: the path-based classification wasn't enough\n")
out.append("## Totals\n")
for k in ["in scope","needs Rune check","needs review","skipped"]: out.append(f"- {k}: {c.get(k,0)}")
sk=collections.Counter(r[5] for r in rows if r[4]=="skipped")
for k,v in sk.most_common(): out.append(f"  - skipped, {k}: {v}")
out.append("\n## Rows\n")
out.append("| Commit | Date | PR | Area | Class | Status | Property | Test | Subject |")
out.append("|---|---|---|---|---|---|---|---|---|")
for h,d,pr,area,cls,reason,s,n in rows:
    st="todo" if cls in("in scope","needs Rune check","needs review") else reason
    out.append(f"| `{h}` | {d} | {('#'+pr) if pr else ''} | {md(area)} | {cls} | {st} |  |  | {md(s)} |")
print("\n".join(out))
