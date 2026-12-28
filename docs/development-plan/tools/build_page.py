#!/usr/bin/env python3
"""Builds one HTML page from this plan: python3 docs/development-plan/tools/build_page.py [output.html]
Default output: target/development-plan.html. Standard library only."""
import html
import re
import sys
from pathlib import Path
from datetime import date
from plan_model import PLAN, ROOT, expand, ids, load_all, merged

TOOLS = Path(__file__).resolve().parent
milestones = load_all()
known = {s.id for m in milestones for s in m.slices}
files = {m.path.name: m.id.lower() for m in milestones} | {"00-contracts.md": "contracts", "README.md": "start", "PROGRESS.md": "progress"}
done, main_commit, main_date = merged()
progress = (PLAN / "PROGRESS.md").read_text(encoding="utf-8")
working = set(ids(progress.partition("## Being worked on")[2].partition("\n## ")[0]))
finished = {m.id for m in milestones if all(s.id in done for s in m.slices)}
extra = {m.id: sorted((d for d in done.values() if d.id[:3] == m.id and d.id not in known), key=lambda d: int(d.id[5:])) for m in milestones}
DECISIONS = "https://github.com/offshootdb/offshootdb/blob/main/docs/decisions/"


def day(iso):
    d = date.fromisoformat(iso)
    return f"{d.day} {d:%b}"


def state(s, m):
    """merged, working, next (everything it waits for is merged) or todo."""
    if s.id in done:
        return "merged"
    if s.id in working:
        return "working"
    waits = set(re.findall(r"M\d\d", m.head["Depends on"])) - finished
    return "next" if not waits and all(a in done for a in s.after) else "todo"


STATE = {(s.id): state(s, m) for m in milestones for s in m.slices}
SAY = {"merged": "Merged", "working": "Being worked on", "next": "Next", "todo": "To do"}


def status(sid):
    return f"Merged {day(done[sid].date)}" if sid in done else SAY[STATE[sid]]


def count(m):
    return sum(s.id in done for s in m.slices)


def inline(text, link=True):
    """Escapes, then code, bold and links. Slice ids outside code become links."""
    out = []
    for i, part in enumerate(re.split(r"(`[^`]+`)", text)):
        if i % 2:
            out.append(f"<code>{html.escape(part[1:-1])}</code>")
            continue
        t = html.escape(part, quote=False).replace("&lt;br&gt;", "<br>")
        t = re.sub(r"\*\*(.+?)\*\*", r"<strong>\1</strong>", t)

        def target(m):
            url = m.group(2)
            name, _, frag = url.partition("#")
            url = "#" + (frag.lower() or files[name]) if name in files or not name else url
            return f'<a href="{html.escape(url)}">{m.group(1)}</a>'
        t = re.sub(r"\[([^\]]+)\]\(([^)\s]+)\)", target, t)
        t = re.sub(r"(?<![\w\">/])(https://[^\s<)]+[^\s<).,;])", r'<a href="\1">\1</a>', t)
        if link:
            t = re.sub(r"(?<![\w#>-])(M\d\d-S\d+)(?![\w-])", lambda m: f'<a href="#{m.group(1).lower()}">{m.group(1)}</a>' if m.group(1) in known else m.group(1), t)
        out.append(t)
    return "".join(out)


def table(rows):
    cells = [[c.strip().replace("\0", "|") for c in r.strip().strip("|").replace("\\|", "\0").split("|")] for r in rows]
    head, body = cells[0], cells[2:]
    if head[0] == "Slice" and "Kind" in head:
        head, body = head + ["Status"], [r + [status(r[0])] for r in body]
    label = [html.escape(re.sub(r"[`*]", "", h), quote=True) for h in head]
    th = "".join(f"<th>{inline(h)}</th>" for h in head)
    tr = "".join("<tr>" + "".join(f'<td data-l="{label[i] if i < len(label) else ""}">{inline(c)}</td>' for i, c in enumerate(r)) + "</tr>" for r in body)
    return f'<div class="scroll"><table class="stack"><thead><tr>{th}</tr></thead><tbody>{tr}</tbody></table></div>'


def blocks(text, level=0):
    """A small Markdown reader for the subset these files use."""
    lines, out, i = text.splitlines(), [], 0
    item = re.compile(r"^( *)([-*]|\d+\.) (.*)$")
    while i < len(lines):
        line = lines[i]
        if not line.strip() or line.startswith("<!--"):
            i += 1
        elif line.lstrip().startswith("```"):
            lang, body, i = line.strip()[3:], [], i + 1
            while i < len(lines) and not lines[i].lstrip().startswith("```"):
                body.append(lines[i])
                i += 1
            i += 1
            code = html.escape("\n".join(body), quote=False)
            if lang == "text":
                name = "Prompt for Claude Code" if body and body[0].startswith("You are working") else "Rules at the end of every prompt"
                out.append(f'<div class="prompt"><header><span>{name}</span><button type="button" data-copy>Copy prompt</button></header><pre><code>{code}</code></pre></div>')
            else:
                out.append(f"<pre><code>{code}</code></pre>")
        elif m := re.match(r"^(#{1,4}) (.+)$", line):
            n, t = len(m.group(1)), m.group(2)
            ref = re.match(r"([A-C]\d+)\. ", t)
            out.append(f"<h{n}{f' id={chr(34)}{ref.group(1).lower()}{chr(34)}' if ref else ''}>{inline(t, False)}</h{n}>")
            i += 1
        elif line.startswith("|"):
            rows = []
            while i < len(lines) and lines[i].startswith("|"):
                rows.append(lines[i])
                i += 1
            out.append(table(rows))
        elif m := item.match(line):
            indent, ordered = len(m.group(1)), m.group(2)[0].isdigit()
            items, checks = [], False
            while i < len(lines) and (m := item.match(lines[i])) and len(m.group(1)) == indent and m.group(2)[0].isdigit() == ordered:
                body, sub, i = m.group(3), [], i + 1
                while i < len(lines) and (not lines[i].strip() and i + 1 < len(lines) and lines[i + 1].startswith(" " * (indent + 2)) or lines[i].startswith(" " * (indent + 2))):
                    sub.append(lines[i][indent + 2:])
                    i += 1
                if body.startswith("[ ] "):
                    body, checks = body[4:], True
                while sub and sub[0].strip() and not item.match(sub[0]) and not sub[0].lstrip().startswith("```"):
                    body += " " + sub.pop(0).strip()
                pad = min((len(x) - len(x.lstrip()) for x in sub if x.strip()), default=0)
                items.append(f"<li>{inline(body)}{blocks(chr(10).join(x[pad:] for x in sub)) if sub else ''}</li>")
            tag = "ol" if ordered else "ul"
            out.append(f"<{tag}{' class=checks' if checks else ''}>{''.join(items)}</{tag}>")
        else:
            para = []
            while i < len(lines) and lines[i].strip() and not re.match(r"^(#{1,4} |\||```|<!--)", lines[i]) and not item.match(lines[i]):
                para.append(lines[i].strip())
                i += 1
            out.append(f"<p>{inline(' '.join(para))}</p>")
    return "\n".join(out)


def milestone(m):
    text = expand(m.text).split("\n", 1)[1]
    parts = re.split(r"^## (M\d\d-S\d+) (.+)$", text, flags=re.M)
    left = [s.id for s in m.slices if s.id not in done]
    line = f"<strong>{count(m)} of {len(m.slices)} slices merged.</strong>" + (f" Left: {inline(', '.join(left))}." if 0 < len(left) < len(m.slices) else "")
    if extra[m.id]:
        line += " Added while building: " + ", ".join(f'<a href="{DECISIONS}{d.id}.md">{d.id}</a> {inline(d.title, False)} (merged {day(d.date)})' for d in extra[m.id]) + "."
    out = [f"<h1>{m.id} · {inline(m.title, False)}</h1>", f'<p class="state">{line}</p>', blocks(parts[0])]
    kinds = {s.id: s for s in m.slices}
    for sid, title, body in zip(parts[1::3], parts[2::3], parts[3::3]):
        k = kinds[sid].kind
        out.append(f'<h2 class="slice" id="{sid.lower()}"><a class="sid" href="#{sid.lower()}">{sid}</a>{inline(title, False)}<span class="tag {k.lower()}">{k}</span><span class="tag is-{STATE[sid]}">{status(sid)}</span></h2>')
        out.append(blocks(body))
    return "\n".join(out)


def keep(text):
    return re.sub(r"Gate (\d)", "Gate\u00a0\\1", text)


def phases():
    seen = {}
    for m in milestones:
        n, _, name = m.head["Phase"].partition(", ")
        seen.setdefault(n, [name, []])[1].append(m)
    return seen


def phase_map():
    rows = []
    for n, (name, ms) in phases().items():
        depth = {}
        for m in ms:
            deps = [d for d in re.findall(r"M\d\d", m.head["Depends on"]) if d in depth]
            depth[m.id] = 1 + max((depth[d] for d in deps), default=0)
        steps = [[m for m in ms if depth[m.id] == d] for d in sorted(set(depth.values()))]
        cols = "".join('<div class="step">' + "".join(
            f'<a class="box{" gate" if any(s.kind == "Gate" for s in m.slices) else " plan" if m.head["Phase"].startswith("6") else ""}" href="#{m.id.lower()}"><b>{m.id}<span>{count(m)}/{len(m.slices)}</span></b>{keep(inline(m.title, False))}</a>' for m in st) + "</div>" for st in steps)
        rows.append(f'<div class="row"><b>Phase {n}<br>{html.escape(name[:1].upper() + name[1:])}</b><div class="steps">{cols}</div></div>')
    return '<div class="map" aria-label="Milestones by phase, in the order they run">' + "".join(rows) + "</div>"


def gate_table(rows):
    """The rehearsal of a gate: the first number of each row as a bar, with the limit marked."""
    cells = [[c.strip() for c in r.strip("| ").split("|")] for r in rows]
    limit, top = 3, 4
    out = [f'<div class="gate" style="--limit:{limit / top:.0%}"><div class="g head"><span>Dataset</span><span>Decoding, times Parquet <b>(at least {limit})</b></span><span>To Parquet <b>(at most 1.15)</b></span><span>To RocksDB <b>(below 1)</b></span></div>']
    for name, speed, parquet, rocks in cells[2:]:
        met = float(speed) >= limit
        out.append(f'<div class="g"><code>{html.escape(name)}</code><span class="bar{" met" if met else ""}"><i style="width:{min(float(speed) / top, 1):.1%}"></i><b>{speed}</b></span><span data-l="To Parquet">{parquet}</span><span data-l="To RocksDB">{rocks}</span></div>')
    return "".join(out) + "</div>"


def progress_page():
    planned = [s for m in milestones for s in m.slices]
    merged_now = sum(s.id in done for s in planned)
    added = sum(map(len, extra.values()))
    title, _, rest = progress.partition("\n")
    lead, _, rest = rest.strip().partition("\n\n")
    now = next(n for n, (_, ms) in phases().items() if any(m.id not in finished for m in ms))
    yours = [s for s in planned if s.kind != "Build" and s.id not in done]
    out = [f"<h1>{inline(title[2:], False)}</h1>", f'<p class="lead">{inline(lead)}</p>']
    out.append(f'<div class="figures"><div><b>{merged_now}<small> of {len(planned)}</small></b>planned slices merged</div><div><b>{len(finished)}<small> of {len(milestones)}</small></b>milestones complete</div><div><b>{now}<small> of {len(phases())}</small></b>is the phase you are in</div><div><b>{len(yours)}</b>slices left that need you</div></div>')
    out.append(f'<p class="note">Counted from <code>main</code> at <code>{main_commit}</code>, {day(main_date)}. {added} more slices were added while building.</p>')
    out.append('<div class="phases">' + "".join(f'<div class="m"><span>Phase {n}: {keep(html.escape(name))}</span><div class="meter"><i style="width:{sum(map(count, ms)) / sum(len(m.slices) for m in ms):.1%}"></i></div><span>{sum(map(count, ms))}/{sum(len(m.slices) for m in ms)}</span></div>' for n, (name, ms) in phases().items()) + "</div>")
    head, out = out, []
    out.append('<h2 id="every-slice">Every slice</h2><div class="board">')
    out.append('<p class="key"><span><i class="c is-merged"></i>merged</span><span><i class="c is-working"></i>being worked on</span><span><i class="c is-next"></i>next</span><span><i class="c is-todo"></i>to do</span><span><i class="c is-todo you"></i>needs you</span></p>')
    for n, (name, ms) in phases().items():
        total, have = sum(len(m.slices) for m in ms), sum(map(count, ms))
        out.append(f'<h3>Phase {n}: {keep(html.escape(name))}<small>{have} of {total}</small></h3>')
        for m in ms:
            cells = "".join(f'<a class="c is-{STATE[s.id]}{" you" if s.kind != "Build" else ""}" href="#{s.id.lower()}" title="{html.escape(f"{s.id} {s.title}: {status(s.id)}", quote=True)}" aria-label="{html.escape(f"{s.id} {s.title}: {status(s.id)}", quote=True)}"></a>' for s in m.slices)
            cells += "".join(f'<a class="c is-merged plus" href="{DECISIONS}{d.id}.md" title="{html.escape(f"{d.id} {d.title}: added, merged {day(d.date)}", quote=True)}" aria-label="{html.escape(f"{d.id} {d.title}: added, merged {day(d.date)}", quote=True)}">+</a>' for d in extra[m.id])
            cells += "".join(f'<span class="c is-working" title="{w}: added, being worked on" role="img" aria-label="{w}: added, being worked on"></span>' for w in sorted(working) if w[:3] == m.id and w not in known and w not in done)
            out.append(f'<div class="m"><a href="#{m.id.lower()}"><b>{m.id}</b> {keep(inline(m.title, False))}</a><div class="cells">{cells}</div><span>{count(m)}/{len(m.slices)}</span></div>')
    out.append("</div>")
    board, out = out, head
    gate = re.compile(r"^\| Dataset \|.*?(?=\n\n)", re.M | re.S)
    parts = gate.split(rest)
    tables = gate.findall(rest)
    for i, part in enumerate(parts):
        out.append(blocks(part))
        if i < len(tables):
            out.append(gate_table(tables[i].splitlines()))
    out += board
    return "\n".join(out)


def owner_page():
    out = ["<h1>Slices that need you</h1>", "<p>Owner slices are done by hand. Gate slices are measured runs on the lab machine that end in your decision. The next stage waits for each of them.</p>"]
    for m in milestones:
        rows = [s for s in m.slices if s.kind != "Build"]
        if rows:
            out.append(f'<h2><a href="#{m.id.lower()}">{m.id}</a> {inline(m.title, False)}</h2>')
            out.append(table(["| Slice | What you do | Kind | Runs after |", "|---|---|---|---|"] + [f"| {s.id} | {s.title} | {s.kind} | {', '.join(s.after) or 'nothing'} |" for s in rows]))
    return "\n".join(out)


readme = (PLAN / "README.md").read_text(encoding="utf-8") if (PLAN / "README.md").exists() else "# OffshootDB development plan\n"
readme = expand(readme)
readme = re.sub(r"<!--n:\w+-->", "", readme)
start = blocks(readme).replace("<p>PHASE-MAP</p>", phase_map())
contracts = blocks((PLAN / "00-contracts.md").read_text(encoding="utf-8"))
nav = ['<a href="#progress" data-page="progress"><span>Where we stand</span></a>', '<a href="#start" data-page="start"><span>How to use this plan</span></a>', '<a href="#contracts" data-page="contracts"><span>Shared contracts</span></a>', '<a href="#owner" data-page="owner"><span>Slices that need you</span></a>']
opts = ['<option value="progress">Where we stand</option>', '<option value="start">How to use this plan</option>', '<option value="contracts">Shared contracts</option>', '<option value="owner">Slices that need you</option>']
for n, (name, ms) in phases().items():
    nav.append(f"<h2>Phase {n}: {html.escape(name)}</h2>")
    for m in ms:
        nav.append(f'<a href="#{m.id.lower()}" data-page="{m.id.lower()}"><span class="mid">{m.id}</span><span>{inline(m.title, False)}</span><span class="n">{count(m)}/{len(m.slices)}</span></a>')
        opts.append(f'<option value="{m.id.lower()}">{m.id} · {html.escape(m.title)}</option>')
pages = [("progress", progress_page()), ("start", start), ("contracts", contracts), ("owner", owner_page())] + [(m.id.lower(), milestone(m)) for m in milestones]
sections = "\n".join(f'<section id="{i}" class="page"{"" if i == "progress" else " hidden"}>\n{b}\n</section>' for i, b in pages)
page = f"""<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>OffshootDB development plan</title>
<meta name="claude:search" content="A development plan and progress tracker for building a database. The first page shows which slices are merged, what is being worked on, what comes next and how the first gate looks in rehearsal. Behind it, every milestone lists its slices with files, reasons and a prompt to copy into a coding session. Also called a roadmap, project status page or work breakdown.">
<meta name="viewport" content="width=device-width, initial-scale=1">
<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=Literata:opsz,wght@7..72,400;7..72,600&family=IBM+Plex+Mono:wght@400;500&display=swap">
<style>
{(TOOLS / "page.css").read_text(encoding="utf-8")}</style>
</head>
<body>
<div class="pick"><select id="pick" aria-label="Go to">{"".join(opts)}</select></div>
<div class="shell">
<nav aria-label="Milestones">
<p class="brand">OffshootDB development plan</p>
{chr(10).join(nav)}
</nav>
<main>
{sections}
</main>
</div>
<script>
{(TOOLS / "page.js").read_text(encoding="utf-8")}</script>
</body>
</html>
"""
out = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "target" / "development-plan.html"
out.parent.mkdir(parents=True, exist_ok=True)
out.write_text(page, encoding="utf-8")
print(f"{out} ({len(page) / 1e6:.2f} MB, {len(milestones)} milestones, {len(known)} slices)")
