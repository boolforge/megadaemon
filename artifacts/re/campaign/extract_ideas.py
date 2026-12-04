import json, os, re, pathlib, collections

root = pathlib.Path("/workspace/md-root/artifacts/re/campaign/dossiers")
out = []
for f in sorted(root.glob("*.md")):
    txt = f.read_text(encoding="utf-8", errors="replace")
    lines = txt.splitlines()
    repo = lines[0].lstrip("# ").strip() if lines else f.stem
    lic = ""
    for l in lines[:8]:
        m = re.search(r"License:\s*(.+?)\s*\|", l)
        if m:
            lic = m.group(1).strip()
            break
    def section(name):
        out_s, on = [], False
        for l in lines:
            if l.startswith("## "):
                on = (l[3:].strip().lower().startswith(name.lower()))
                continue
            if on:
                out_s.append(l)
        return out_s
    ideas = []
    for l in section("Las tres mejores ideas"):
        m = re.match(r"^(\d+)\.\s+\*\*(.+?)\*\*", l.strip())
        if m:
            ideas.append({"n": int(m.group(1)), "idea": m.group(2).strip()})
    takes = []
    for l in section("Que podria tomar MegaDaemon"):
        if l.strip().startswith("- ") or l.strip().startswith("* "):
            takes.append(l.strip().lstrip("-* ").strip())
    risks = []
    for l in section("Riesgos"):
        if l.strip().startswith("- ") or l.strip().startswith("* "):
            risks.append(l.strip().lstrip("-* ").strip())
    out.append({
        "file": f.name, "repo": repo, "license": lic,
        "ideas": ideas, "takes": takes, "risks": risks,
        "n_ideas": len(ideas), "n_takes": len(takes),
    })

pathlib.Path("/workspace/md-root/artifacts/re/campaign/ideas.json").write_text(
    json.dumps(out, ensure_ascii=False, indent=1), encoding="utf-8")

def norm(s):
    s = s.lower()
    s = re.sub(r"\*\*", "", s)
    s = re.sub(r"\b(el|la|los|las|un|una|de|del|del|que|y|o|a|en|con|por|para|sin|se|su|sus|al|lo)\b", " ", s)
    s = re.sub(r"[^a-z0-9 ]+", " ", s)
    words = [w for w in s.split() if len(w) > 3]
    return " ".join(sorted(set(words))[:8])

counter = collections.Counter()
for d in out:
    seen = set()
    for i in d["ideas"]:
        k = norm(i["idea"])
        if k and k not in seen:
            counter[k] += 1
            seen.add(k)

top = counter.most_common(40)
print("dosieres:", len(out))
print("con 3 ideas:", sum(1 for d in out if d["n_ideas"] >= 3))
print("licencias:", collections.Counter(d["license"].split("-")[0].strip() or "?" for d in out).most_common(12))
print("--- ideas mas repetidas (palabras clave) ---")
for k, c in top[:25]:
    print(c, "|", k)
