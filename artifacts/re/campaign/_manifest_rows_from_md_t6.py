import os, re, io, json
C = "/workspace/md-root/artifacts/re/campaign"
D = os.path.join(C, "dossiers")
full = """lencx/ChatGPT hampshirecottage-ai/ootk-thoth-engine deepakbr14/yori-chatgpt CryAdmin/CryGUARD doit9816/codex-account-switcher lazygophers/aidog ximatai/codexone yyjeqhc/webcodex WUXM5/AuthBaton vayungodara/cliproxy-rs WiggidyW/diverge-grok-bot-unofficial jeremychone/rust-genai faburry23/ccboard AAnakinJ/baguette Rigel-Prometheus/auto-resume-for-codex wenxig/alvin9999-sub treeleaves30760/all-code Joey-Kot/Codex-Pass ArunasishRoychowdhuty/arunex-dretro-mcp Tinkerzyx/Codex-Switch BAKUMAN-0704/codex-swicth hazemdawahi/fewer DKotsyuba/agent-run getployz/ployz ilmal/agents isene/fleet xspidero/RopilotAntigravity KarpelesLab/atelier revincolabs/kilat-code gasher1985/CrissCross minhdn-del/dnminh-ai-workspace 1wxxk/replynoti-for-chatgpt LamantinAI/albert ugurboz/openchef alexandru/crumbs postbiancheng/halo-codex mizaawa/ZakoProxyCLI avensolutions/ai-allowance raine/claude-code-proxy cobhc95/LitePilot jemraider21/space-tether-chatgpt qiaojinxia/okapi""".split()
BT = chr(96)
Q = BT
LINE = re.compile(r'(?m)^-\s*(?:\*\*Puerto directo:\*\*\s*)?' + Q + r'([^' + Q + r']+)' + Q + r'\s*(?:\(([^)]*)\))?\s*->\s*' + Q + r'([^' + Q + r']+)' + Q)
rows = []
for repo in full:
    s = repo.replace("/", "__")
    t = io.open(os.path.join(D, s + ".md"), encoding="utf-8").read()
    lic = re.search(r'(?m)^- License: ([^|]+)\|', t).group(1).strip()
    pl = [(g.group(1).strip(), re.sub(Q, "", g.group(2) or "").strip(), g.group(3).strip()) for g in LINE.finditer(t)]
    files = []
    for path, sym, dest in pl:
        if path not in files:
            files.append(path)
    rows.append([repo, lic, len(pl), files, ""])
json.dump(rows, open(os.path.join(C, "_manifest_rows_t6.json"), "w"), ensure_ascii=False, indent=1)
print("filas regeneradas desde los .md:", len(rows), "| lineas de puerto:", sum(r[2] for r in rows))
