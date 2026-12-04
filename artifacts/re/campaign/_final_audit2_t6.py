import os, re, json, collections
D = "/workspace/md-root/artifacts/re/campaign/dossiers"
full = """lencx/ChatGPT hampshirecottage-ai/ootk-thoth-engine deepakbr14/yori-chatgpt CryAdmin/CryGUARD doit9816/codex-account-switcher lazygophers/aidog ximatai/codexone yyjeqhc/webcodex WUXM5/AuthBaton vayungodara/cliproxy-rs WiggidyW/diverge-grok-bot-unofficial jeremychone/rust-genai faburry23/ccboard AAnakinJ/baguette Rigel-Prometheus/auto-resume-for-codex wenxig/alvin9999-sub treeleaves30760/all-code Joey-Kot/Codex-Pass ArunasishRoychowdhuty/arunex-dretro-mcp Tinkerzyx/Codex-Switch BAKUMAN-0704/codex-swicth hazemdawahi/fewer DKotsyuba/agent-run getployz/ployz ilmal/agents isene/fleet xspidero/RopilotAntigravity KarpelesLab/atelier revincolabs/kilat-code gasher1985/CrissCross minhdn-del/dnminh-ai-workspace 1wxxk/replynoti-for-chatgpt LamantinAI/albert ugurboz/openchef alexandru/crumbs postbiancheng/halo-codex mizaawa/ZakoProxyCLI avensolutions/ai-allowance raine/claude-code-proxy cobhc95/LitePilot jemraider21/space-tether-chatgpt qiaojinxia/okapi""".split()
H = ["## Que es","## Stack","## Arquitectura","## Las tres mejores ideas","## Qué podría tomar MegaDaemon","## Riesgos"]
BT = chr(96)
Q = BT
PORT_RE = re.compile(r"(?m)^-\s*(?:\*\*Puerto directo:\*\*\s*)?" + Q + r"([^" + Q + r"]+)" + Q + r"\s*\(([^)]*)\)\s*->\s*" + Q + r"([^" + Q + r"]+)" + Q)
problems, ports_total = [], 0
lic_counts = collections.Counter()
nolic = []
dest_use = collections.Counter()
reimpl = {}
for r in full:
    s = r.replace("/", "__")
    p = os.path.join(D, s + ".md")
    if not os.path.exists(p):
        problems.append(("MISSING", s)); continue
    t = open(p, encoding="utf-8").read()
    for h in H:
        if t.count(h) != 1:
            problems.append(("HEADCOUNT", s, h, t.count(h)))
    try:
        pos = [t.index(h) for h in H]
        if pos != sorted(pos):
            problems.append(("ORDER", s))
    except ValueError:
        pass
    if BT*3 in t:
        problems.append(("FENCE", s))
    ms = PORT_RE.findall(t)
    ports_total += len(ms)
    if len(ms) < 1:
        problems.append(("PORTS", s, len(ms)))
    ms = [(a, re.sub(Q, "", b).strip(), c) for a, b, c in ms]
    for path, sym, dest in ms:
        dest_use[dest] += 1
    reimpl[s] = t.count("(reimplementar: no hay permiso de copiar)")
    if reimpl[s] and reimpl[s] != len(ms):
        problems.append(("MIXED-LABEL", s, reimpl[s], len(ms)))
    lic = re.search(r"(?m)^- License: ([^|]+)\|", t).group(1).strip()
    lic_counts[lic] += 1
    sec = t.split("## Riesgos", 1)[1].strip()
    v = ""
    for line in sec.split(chr(10)):
        line = line.strip()
        if line.startswith("- "):
            v = line; break
    low = lic.lower()
    is_nolic = low.startswith("none") or low.startswith("no license") or ("sin licencia" in low) or ("not found" in low) or ("no license" in low)
    if is_nolic:
        nolic.append(s)
        if "NO HAY PERMISO DE COPIAR" not in v:
            problems.append(("NO-COPY-MISSING", s, v[:100]))
        if "reimplementar" not in v:
            problems.append(("REIMPL-VERDICT-MISSING", s))
        if reimpl[s] != 4:
            problems.append(("REIMPL-LABEL-MISSING", s, reimpl[s]))
    else:
        if "NO HAY PERMISO DE COPIAR" in v:
            problems.append(("NO-COPY-IN-LICENSED", s))
    if not re.search(r"(?m)^- URL: https://github\.com/", t):
        problems.append(("URL", s))
    if "NOT REACHED" in t:
        problems.append(("NOTREACHED", s))
    if "Size:" not in t:
        problems.append(("SIZE", s))
print("dosiers:", len(full), "| lineas de puerto:", ports_total)
print("sin licencia con veredicto NO HAY PERMISO DE COPIAR:", len(nolic))
for x in sorted(nolic): print("   -", x)
print("PROBLEMAS:", len(problems))
for pr in problems: print("   ", pr)
print("licencias:")
for k, v in lic_counts.most_common(): print("   %-52s %d" % (k, v))
print("destinos mas usados:")
for k, v in dest_use.most_common(12): print("   %-42s %d" % (k, v))
json.dump({"dest_use": dict(dest_use), "nolic": nolic, "lic": dict(lic_counts)}, open("/workspace/md-root/artifacts/re/campaign/_audit2_t6.json","w"), indent=1, ensure_ascii=False)
