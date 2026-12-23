"""Reads the milestone files of this plan. Used by check_plan.py and build_page.py. Standard library only."""
import re
from dataclasses import dataclass, field
from pathlib import Path

PLAN = Path(__file__).resolve().parent.parent
ROOT = PLAN.parent.parent
RULES = (PLAN / "tools" / "rules.txt").read_text(encoding="utf-8").strip()
MARKER = "<<RULES>>"
RULES_HEAD = RULES.splitlines()[0]


@dataclass
class Slice:
    id: str
    title: str
    milestone: str
    kind: str = ""
    category: str = ""
    stage: int = 0
    after: list = field(default_factory=list)
    adds: list = field(default_factory=list)
    changes: list = field(default_factory=list)
    sections: dict = field(default_factory=dict)
    prompt: str = ""
    checklist: list = field(default_factory=list)


@dataclass
class Milestone:
    id: str
    title: str
    path: Path
    head: dict = field(default_factory=dict)
    map_rows: list = field(default_factory=list)
    slices: list = field(default_factory=list)
    check: str = ""
    text: str = ""


def ids(text):
    return re.findall(r"M\d\d-S\d+", text)


def expand(text):
    """Puts the current rules at the end of every prompt, replacing the marker or an older copy."""
    text = text.replace(MARKER, RULES)
    pattern = re.compile(re.escape(RULES_HEAD) + r"\n.*?(?=\n```)", re.S)
    return pattern.sub(lambda _: RULES, text)


def split_sections(body, mark):
    parts, name, buf, fence = [], None, [], False
    for line in body.splitlines():
        if line.startswith("```"):
            fence = not fence
        if not fence and line.startswith(mark + " "):
            parts.append((name, "\n".join(buf)))
            name, buf = line[len(mark) + 1:].strip(), []
        else:
            buf.append(line)
    parts.append((name, "\n".join(buf)))
    return parts


def load(path):
    text = path.read_text(encoding="utf-8")
    first = text.splitlines()[0]
    m = re.match(r"# (M\d\d) · (.+)", first)
    if not m:
        raise ValueError(f"{path.name}: first line must be '# Mxx · Title'")
    ms = Milestone(m.group(1), m.group(2).strip(), path, text=text)
    for name, body in split_sections(text, "##"):
        if name is None:
            for key, val in re.findall(r"\*\*(.+?):\*\*\s*(.+?)(?:<br>)?\s*$", body, re.M):
                ms.head[key] = val.strip()
        elif name == "Slice map":
            for row in body.splitlines():
                cells = [c.strip() for c in row.strip().strip("|").split("|")]
                if len(cells) == 5 and re.fullmatch(r"M\d\d-S\d+", cells[0]):
                    ms.map_rows.append(cells)
        elif name == "Milestone check":
            ms.check = body.strip()
        else:
            m = re.match(r"(M\d\d-S\d+) (.+)", name)
            if not m:
                raise ValueError(f"{path.name}: unknown section '## {name}'")
            s = Slice(m.group(1), m.group(2).strip(), ms.id)
            for sub, sbody in split_sections(body, "###"):
                if sub is None:
                    get = lambda k: (re.search(rf"- \*\*{k}:\*\*\s*(.+)", sbody) or [None, ""])[1].strip()
                    s.kind, s.category = get("Kind"), get("Category")
                    s.stage = int(get("Stage") or 0)
                    s.after = ids(get("Runs after"))
                else:
                    s.sections[sub] = sbody.strip()
            for verb, p in re.findall(r"^- (Add|Change): `([^`]+)`", s.sections.get("Files", ""), re.M):
                (s.adds if verb == "Add" else s.changes).append(p)
            pm = re.search(r"```text\n(.*?)\n```", s.sections.get("Prompt", ""), re.S)
            s.prompt = pm.group(1) if pm else ""
            s.checklist = re.findall(r"^- \[ \] (.+)", s.sections.get("Owner checklist", ""), re.M)
            ms.slices.append(s)
    return ms


def load_all():
    return [load(p) for p in sorted(PLAN.glob("M[0-9][0-9]-*.md"))]
