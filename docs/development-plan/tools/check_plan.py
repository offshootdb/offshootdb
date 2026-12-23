#!/usr/bin/env python3
"""Checks the milestone files of this plan.

  python3 docs/development-plan/tools/check_plan.py            every milestone
  python3 docs/development-plan/tools/check_plan.py M05 M06    only what concerns these milestones
  python3 docs/development-plan/tools/check_plan.py --expand   also write the current rules into every prompt

Exit code 1 when there is an error. Warnings do not fail.
"""
import re
import sys
from plan_model import MARKER, PLAN, ROOT, RULES, expand, ids, load_all

HOT = [r"(^|/)Cargo\.toml$", r"^Cargo\.lock$", r"^crates/[^/]+/src/lib\.rs$", r"(^|/)mod\.rs$", r"^crates/base/src/(settings/mod|ids|error)\.rs$",
       r"^fuzz/Cargo\.toml$", r"^deny\.toml$", r"^clippy\.toml$", r"^\.github/workflows/", r"^xtask/src/main\.rs$", r"^CLAUDE\.md$",
       r"^docs/(format|storage|encryption|backup)\.md$"]
KINDS = {"Build", "Owner", "Gate"}
args = [a for a in sys.argv[1:] if not a.startswith("--")]

if "--expand" in sys.argv:
    for p in sorted(PLAN.glob("M[0-9][0-9]-*.md")):
        if args and p.name[:3] not in args:
            continue
        old = p.read_text(encoding="utf-8")
        new = expand(old)
        if new != old:
            p.write_text(new, encoding="utf-8")

errors, warnings = [], []
milestones = load_all()
slices = {s.id: s for m in milestones for s in m.slices}

if "--expand" in sys.argv and (PLAN / "README.md").exists():
    readme = PLAN / "README.md"
    text = expand(readme.read_text(encoding="utf-8"))
    rows = ["| Milestone | Slices | By hand | Stages | Depends on | Goes live when |", "|---|---|---|---|---|---|"]
    for m in milestones:
        hand = sum(s.kind != "Build" for s in m.slices)
        rows.append(f"| [{m.id} · {m.title}]({m.path.name}) | {len(m.slices)} | {hand} | {max(s.stage for s in m.slices)} | {m.head['Depends on']} | {m.head['Goes live when']} |")
    text = re.sub(r"(<!--table:milestones-->\n).*?(<!--/table:milestones-->)", lambda k: k.group(1) + "\n".join(rows) + "\n" + k.group(2), text, flags=re.S)
    counts = {"milestones": len(milestones), "slices": len(slices), "hand": sum(s.kind != "Build" for s in slices.values())}
    for key, n in counts.items():
        text = re.sub(rf"(<!--n:{key}-->)\d*", lambda k: f"{k.group(1)}{n}", text)
    readme.write_text(text, encoding="utf-8")
by_id = {m.id: m for m in milestones}
contracts = (PLAN / "00-contracts.md").read_text(encoding="utf-8")
b24 = {tuple(ids(line)[:1]): set(ids(line)[1:]) for line in contracts.split("### B24.")[1].split("### B25.")[0].splitlines() if ids(line)}


def err(where, msg):
    if not args or where[:3] in args:
        errors.append(f"{where}: {msg}")


def warn(where, msg):
    if not args or where[:3] in args:
        warnings.append(f"{where}: {msg}")


def overlap(a, b):
    return a == b or (a.endswith("/") and b.startswith(a)) or (b.endswith("/") and a.startswith(b))


def depends(ms, seen=None):
    seen = set() if seen is None else seen
    for d in re.findall(r"M\d\d", ms.head.get("Depends on", "")):
        if d not in seen and d in by_id:
            seen.add(d)
            depends(by_id[d], seen)
    return seen


def before(sid, seen=None):
    """Every slice that is merged before sid starts."""
    seen = set() if seen is None else seen
    s = slices[sid]
    direct = set(s.after) | {x.id for d in depends(by_id[s.milestone]) for x in by_id[d].slices}
    direct |= {x.id for x in by_id[s.milestone].slices if x.stage < s.stage}
    for d in direct:
        if d in slices and d not in seen:
            seen.add(d)
            before(d, seen)
    return seen


added_by = {}
for m in milestones:
    for key in ("Goal", "Phase", "Depends on", "Spec", "Switches", "Reserved ids", "Goes live when"):
        if not m.head.get(key):
            err(m.id, f"header line '{key}' is missing")
    if not m.check:
        err(m.id, "no '## Milestone check'")
    if [r[0] for r in m.map_rows] != [s.id for s in m.slices]:
        err(m.id, "slice map and slice headings differ")
    for row, s in zip(m.map_rows, m.slices):
        want = [s.id, s.title, s.kind, str(s.stage), ", ".join(s.after) or "none"]
        if row[:4] != want[:4] or set(ids(row[4])) != set(s.after):
            err(s.id, f"slice map row {row} does not match the slice {want}")
    if re.search(r"^</?(content|invoke|parameter|function)|antml", m.text, re.M):
        err(m.id, "contains leftover text of a tool call")
    if "\u2014" in m.text or "\u2013" in m.text:
        err(m.id, "contains a long dash")
    if (n := len(m.slices)) != len({s.id for s in m.slices}):
        err(m.id, f"duplicate slice ids among {n}")

    last = max((s.stage for s in m.slices), default=0)
    build_stages = [s.stage for s in m.slices if s.kind == "Build"]
    for s in m.slices:
        if s.kind not in KINDS:
            err(s.id, f"kind '{s.kind}' is not Build, Owner or Gate")
        if not s.stage or not s.category:
            err(s.id, "stage or category is missing")
        for sec in ("Files", "How", "Why", "Impact", "Prompt"):
            if not s.sections.get(sec):
                err(s.id, f"section '{sec}' is missing")
        if s.kind != "Build" and len(s.checklist) < 2:
            err(s.id, "an Owner or Gate slice needs a checklist")
        if not re.search(r"\b(Green|Amber|Red)\b", s.sections.get("Impact", "")):
            err(s.id, "Impact does not name a merge tier")
        for a in s.after:
            if a not in slices:
                (warn if a[:3] not in by_id else err)(s.id, f"runs after {a}, which does not exist")
            elif a[:3] == m.id:
                if slices[a].stage >= s.stage:
                    err(s.id, f"runs after {a}, which is not in an earlier stage")
            elif a[:3] not in depends(m) and a not in b24.get((s.id,), set()):
                err(s.id, f"waits for {a}, but contracts B24 does not list it")
        files = s.adds + s.changes
        if len(files) != len(set(files)):
            err(s.id, "a file is listed twice")
        for f in files:
            if "*" in f or " " in f or f.startswith("/"):
                err(s.id, f"path '{f}' is not explicit")
        for f in s.adds:
            if f in added_by and not f.endswith("/"):
                err(s.id, f"adds {f}, already added by {added_by[f]}")
            added_by.setdefault(f, s.id)
        hot = [f for f in files if any(re.search(h, f) for h in HOT)]
        alone = sum(x.stage == s.stage for x in m.slices) == 1
        design = bool(re.search(r"docs/(format|storage|encryption|backup)\.md$", " ".join(files)))
        if hot and not alone and s.id != "M01-S7" and not design:
            err(s.id, f"touches hot files outside a scaffold or wiring stage: {hot}")
        for t in m.slices:
            if t.stage == s.stage and t.id > s.id:
                for a in files:
                    for b in t.adds + t.changes:
                        if overlap(a, b):
                            err(s.id, f"shares {a} with {t.id} in stage {s.stage}")
        p = s.prompt
        if not p:
            err(s.id, "no ```text prompt")
            continue
        head = f"You are working in the OffshootDB repository. This is slice {s.id} of docs/development-plan/{m.path.name}."
        if p.splitlines()[0] != head:
            err(s.id, f"first prompt line must be: {head}")
        need = ["Read first:", "Goal:", "Files:", "Check:", "Do not build:", "Done when:"]
        need += ["Build:", "Tests to write:"] if s.kind == "Build" and "documents only" not in p else []
        need += ["Results from the owner"] if s.kind != "Build" else []
        for w in need:
            if w not in p and not (w == "Do not build:" and "Do not" in p):
                err(s.id, f"prompt has no '{w}'")
        if not (p.rstrip().endswith(MARKER) or p.rstrip().endswith(RULES)):
            err(s.id, "prompt does not end with the rules")
        block = re.search(r"^Files:\n(.*?)(?=^[^\s-])", p + "\nEND", re.M | re.S)
        named = set(re.findall(r"[\w./@+-]*[\w@+-]+(?:/|\.\w+)[\w./@+-]*|LICENSE|Cargo\.lock|CURRENT", block.group(1))) if block else set()
        for f in files:
            if block and f not in block.group(1):
                err(s.id, f"prompt Files list lacks {f}")
        listed = set(files)
        for line in (block.group(1).splitlines() if block else []):
            for f in re.findall(r"(?<![\w/])((?:[\w.@-]+/)+[\w.@-]*[\w@-])(?![\w/])", line):
                if f not in listed and f + "/" not in listed and "." in f.rsplit("/", 1)[-1]:
                    err(s.id, f"prompt Files list has {f}, the slice does not")
        words = len(p.split(RULES)[0].replace(MARKER, "").split())
        if words > 1000 or (s.kind == "Build" and words < 300):
            warn(s.id, f"prompt has {words} words before the rules")

for s in slices.values():
    if args and s.milestone not in args:
        continue
    done = before(s.id)
    for f in s.changes:
        if (ROOT / f).exists():
            continue
        owner = added_by.get(f)
        folder = next((o for d, o in added_by.items() if d.endswith("/") and f.startswith(d)), None)
        if not (owner in done or folder in done):
            err(s.id, f"changes {f}, but " + (f"{owner} adds it later or in parallel" if owner else "no slice adds it"))

for ref in sorted(set(re.findall(r"M\d\d-S\d+", contracts))):
    if ref[:3] in by_id and ref not in slices:
        err(ref[:3], f"the contracts name {ref}, which does not exist")
for m in milestones:
    for ref in sorted(set(ids(m.text))):
        if ref[:3] in by_id and ref not in slices:
            err(m.id, f"mentions {ref}, which does not exist")

readme = PLAN / "README.md"
if not args and readme.exists():
    text = readme.read_text(encoding="utf-8")
    cover = text.split("## Where each feature")[-1].split("\n## ")[0]
    spec = (ROOT / "DATABASE_SPEC.md").read_text(encoding="utf-8")
    rows = re.findall(r"^\| [^|]+ \| ([^|]+) \| [^|]+ \| [\d, ]+ \|", spec.split("## 5. Feature matrix")[1].split("\n## ")[0], re.M)
    for f in rows:
        if f"| {f.strip()} |" not in cover:
            errors.append(f"README: feature '{f.strip()}' has no slice")
    for ref in ids(text):
        if ref not in slices:
            errors.append(f"README: mentions {ref}, which does not exist")
    for m in milestones:
        if m.id not in text:
            errors.append(f"README: does not list {m.id}")

print(f"{len(milestones)} milestones, {len(slices)} slices: "
      f"{sum(s.kind == 'Build' for s in slices.values())} Build, {sum(s.kind == 'Owner' for s in slices.values())} Owner, {sum(s.kind == 'Gate' for s in slices.values())} Gate")
for w in warnings:
    print("warning:", w)
for e in errors:
    print("ERROR:", e)
print("PLAN CHECK FAILED" if errors else "PLAN CHECK PASSED")
sys.exit(bool(errors))
