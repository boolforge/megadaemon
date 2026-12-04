import json, re, pathlib, collections

data = json.loads(pathlib.Path("/workspace/md-root/artifacts/re/campaign/ideas.json").read_text(encoding="utf-8"))

# A) rutas de integracion que Concentran mas ideas
rutas = collections.Counter()
repo_rutas = collections.defaultdict(set)
for d in data:
    texto = " ".join([i["idea"] for i in d["ideas"]] + d["takes"] + d["risks"])
    for m in re.findall(r"rust-core/src/[A-Za-z0-9_/]+\.rs", texto):
        rutas[m] += 1
        repo_rutas[m].add(d["repo"])

# B) temas (lexicon tecnico)
TEMAS = {
  "enrutado con cooldowns y failover": ["cooldown", "failover", "router", "routing", "retry", "reintento", "429", "rate limit"],
  "cuota por ventana y prioridad de gasto": ["quota", "cuota", "credit", "window", "ventana", "expiry", "caduca", "budget", "presupuesto"],
  "cache de prompt (tokens cacheados)": ["cache", "cached", "cacheado", "prompt cache"],
  "transaccion con rollback": ["rollback", "transaction", "transaccion", "manifest", "manifiesto", "atomic", "atomica", "preflight"],
  "catalogo verificado en compilacion": ["build.rs", "compile time", "compilacion", "catalogo", "catalog", "schema"],
  "fallo silencioso (responde mal sin avisar)": ["silent", "silencioso", "sin avisar", "quiet", "hallucinat", "wrong answer"],
  "reservas con dueno y reconciliacion": ["lock", "owner", "dueno", "reconcil", "lease", "reservation", "reserva"],
  "credenciales plegadas (copia con rutas)": ["credential", "credencial", "secret", "keyring", "vault", "encrypted", "cifrad", "machine-bound"],
  "code mode (una celda llama a las tools)": ["code mode", "code execution", "celda", "single cell", "tool call", "herramienta"],
  "citas verificables (path:line + hash)": ["citation", "cita", "sha-256", "sha256", "hash", "path:line", "evidence", "evidencia"],
  "salidas deterministas en CI": ["deterministic", "determinista", "reproduc", "snapshot", "clock", "reloj"],
  "un evento normalizado para todos los backends": ["event", "evento", "backend", "session", "sesion", "contract", "contrato"],
  "config nativa de cada herramienta": ["native config", "configuracion nativa", "write the config", "herramienta externa", "cli"],
  "emulador de terminal en proceso": ["vt", "emulator", "emulador", "pty", "terminal"],
  "medir sin trust (el modelo que responde es el pedido)": ["verify", "verificar", "audit", "auditar", "honest", "fiel", "prove"],
}
temas = collections.Counter()
tema_repos = collections.defaultdict(set)
tema_ejemplos = collections.defaultdict(list)
for d in data:
    texto = (" ".join([i["idea"] for i in d["ideas"]])).lower()
    for t, words in TEMAS.items():
        if any(w in texto for w in words):
            temas[t] += 1
            tema_repos[t].add(d["repo"])
            if len(tema_ejemplos[t]) < 4:
                tema_ejemplos[t].append(d["repo"] + " :: " + d["ideas"][0]["idea"][:90])

# C) licencias
def clave(l):
    l = l.lower()
    for k in ["agpl", "gpl", "mpl", "polyform", "cc-by-nc", "noncommercial"]:
        if k in l:
            return "COPYLEFT/NC: " + k
    if "unknown" in l or "noassertion" in l or "no license" in l or "no hay fichero" in l or "sin fichero" in l:
        return "UNKNOWN (sin licencia)"
    if "mit" in l:
        return "MIT"
    if "apache" in l:
        return "Apache"
    if "bsd" in l:
        return "BSD"
    return "otra: " + l[:30]
lics = collections.Counter(clave(d["license"]) for d in data)
copyleft = [d for d in data if "COPYLEFT" in clave(d["license"]) or "UNKNOWN" in clave(d["license"])]

print("=== A) rutas de integracion mas citadas ===")
for r, c in rutas.most_common(25):
    print(f"{c:3d}  {r}")
print()
print("=== B) temas (dosieres que lo traen) ===")
for t, c in temas.most_common():
    print(f"{c:3d}  {t}   ({len(tema_repos[t])} repos distintos)")
print()
print("=== C) licencias ===")
for l, c in lics.most_common():
    print(f"{c:4d}  {l}")
print()
print("repos sin licencia reutilizable:", len(copyleft))
for d in copyleft[:12]:
    print("  -", d["repo"], "|", d["license"][:60])
json.dump({"rutas": rutas.most_common(40), "temas": {t: [c, len(tema_repos[t]), tema_ejemplos[t]] for t, c in temas.most_common()}, "licencias": lics.most_common()}, open("/workspace/md-root/artifacts/re/campaign/sintesis_datos.json", "w", encoding="utf-8"), ensure_ascii=False, indent=1)
