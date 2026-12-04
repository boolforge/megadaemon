import json, os, re, urllib.request, concurrent.futures
D = "/workspace/md-root/artifacts/re/campaign/dossiers"
CACHE = "/workspace/md-root/artifacts/re/campaign/_cache"
MDROOT = "/workspace/md-root"
lic = json.load(open("/workspace/md-root/artifacts/re/campaign/_t2_lic.json"))
files = []
for cls in ("A","B","C","D"):
    files += list(lic[cls])
PAT = re.compile(r"\*\*Puerto directo:\*\* \x60([^\x60]+)\x60 \(([^)]*)\) -> \x60([^\x60]+)\x60")
jobs = []
for fname in files:
    repo = fname[:-3].replace("__", "/")
    src = open(os.path.join(D, fname), encoding="utf-8").read()
    for m in PAT.finditer(src):
        syms = [s.strip().strip(chr(96)) for s in m.group(2).split(",") if s.strip()]
        jobs.append((fname, repo, m.group(1), syms, m.group(3)))
trees = {}
def get_tree(repo):
    if repo not in trees:
        slug = repo.replace("/", "__")
        t = json.load(open(os.path.join(CACHE, slug, "tree.json")))
        trees[repo] = {e["path"] for e in t.get("tree", []) if e.get("type") == "blob"}
    return trees[repo]
def fetch(url):
    try:
        with urllib.request.urlopen(url, timeout=30) as r:
            return r.read().decode("utf-8", "replace")
    except Exception:
        return ""
def check(job):
    fname, repo, path, syms, dest = job
    if path not in get_tree(repo):
        return (fname, path, "FILE_MISSING", syms, dest)
    body = fetch("https://raw.githubusercontent.com/" + repo + "/HEAD/" + path)
    if not body:
        return (fname, path, "FETCH_EMPTY", syms, dest)
    miss = []
    for s in syms:
        for part in re.split(r"[.:]", s):
            if not part: continue
            if not re.search(r"\b" + re.escape(part) + r"\b", body):
                miss.append(s + " (" + part + ")")
    dest_ok = os.path.exists(os.path.join(MDROOT, dest))
    return (fname, path, ("SYM_MISSING: " + "; ".join(miss)) if miss else "OK", syms, dest + ("" if dest_ok else " DEST_MISSING"))
bad = []
with concurrent.futures.ThreadPoolExecutor(max_workers=10) as ex:
    for res in ex.map(check, jobs):
        if res[2] != "OK":
            bad.append(res)
print("citas verificadas:", len(jobs), "| problemas:", len(bad))
for b in bad:
    print(" *", b[0], "|", b[1], "|", b[2], "| dest:", b[4])
