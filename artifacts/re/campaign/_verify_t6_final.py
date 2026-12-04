import io, os, re, json
C = "/workspace/md-root/artifacts/re/campaign"
D = os.path.join(C, "dossiers")
LINE = re.compile(r'(?m)^-\s*(?:\*\*Puerto directo:\*\*\s*)?' + chr(96) + r'([^' + chr(96) + r']+)' + chr(96) + r'\s*(?:\(([^)]*)\))?\s*->\s*' + chr(96) + r'([^' + chr(96) + r']+)' + chr(96))
full = """lencx/ChatGPT hampshirecottage-ai/ootk-thoth-engine deepakbr14/yori-chatgpt CryAdmin/CryGUARD doit9816/codex-account-switcher lazygophers/aidog ximatai/codexone yyjeqhc/webcodex WUXM5/AuthBaton vayungodara/cliproxy-rs WiggidyW/diverge-grok-bot-unofficial jeremychone/rust-genai faburry23/ccboard AAnakinJ/baguette Rigel-Prometheus/auto-resume-for-codex wenxig/alvin9999-sub treeleaves30760/all-code Joey-Kot/Codex-Pass ArunasishRoychowdhuty/arunex-dretro-mcp Tinkerzyx/Codex-Switch BAKUMAN-0704/codex-swicth hazemdawahi/fewer DKotsyuba/agent-run getployz/ployz ilmal/agents isene/fleet xspidero/RopilotAntigravity KarpelesLab/atelier revincolabs/kilat-code gasher1985/CrissCross minhdn-del/dnminh-ai-workspace 1wxxk/replynoti-for-chatgpt LamantinAI/albert ugurboz/openchef alexandru/crumbs postbiancheng/halo-codex mizaawa/ZakoProxyCLI avensolutions/ai-allowance raine/claude-code-proxy cobhc95/LitePilot jemraider21/space-tether-chatgpt qiaojinxia/okapi""".split()
rows, tot, bad = [], 0, []
for repo in full:
    s = repo.replace("/", "__")
    t = io.open(os.path.join(D, s + ".md"), encoding="utf-8").read()
    pl = [[g.group(1).strip(), re.sub(chr(96), "", g.group(2) or "").strip(), g.group(3).strip()] for g in LINE.finditer(t)]
    tot += len(pl)
    if len(pl) != 4:
        bad.append((s, len(pl)))
    rows.append((s, pl))
print("EXTRACCION (regex del jefe): repos con puertos =", len([r for r, p in rows if p]), "| tuplas =", tot)
print("  repos con != 4 tuplas:", bad if bad else "ninguno")
# destinos validos
MODS = set()
for line in io.open(os.path.join(C, "RUST-CORE-MODULOS.md"), encoding="utf-8").read().split(chr(10)):
    m = re.findall(r'(rust-core/src/[A-Za-z0-9_/]+\.rs|crates/[A-Za-z0-9_/-]+)', line)
    for x in m:
        MODS.add(x.strip())
import os as _os
real = set()
for root, dirs, files in _os.walk("/workspace/md-root/rust-core/src"):
    for f in files:
        if f.endswith(".rs"):
            real.add("rust-core/src/" + _os.path.relpath(_os.path.join(root, f), "/workspace/md-root/rust-core/src"))
for root, dirs, files in _os.walk("/workspace/md-root/crates"):
    if "/target/" in root: continue
    for f in files:
        if f.endswith(".rs"):
            real.add("crates/" + _os.path.relpath(_os.path.join(root, f), "/workspace/md-root/crates"))
destc = {}
invalid = []
for s, pl in rows:
    for path, sym, dest in pl:
        destc[dest] = destc.get(dest, 0) + 1
        if dest not in real:
            invalid.append((s, dest))
print("destinos distintos:", len(destc), "| destinos INVALIDOS:", invalid if invalid else "ninguno")
print("top 8 destinos:", sorted(destc.items(), key=lambda x: -x[1])[:8])
