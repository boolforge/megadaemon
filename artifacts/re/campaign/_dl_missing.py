import os, json, re, subprocess, sys
BT = chr(96)
CAMP = '/workspace/md-root/artifacts/re/campaign'
src = open(CAMP + '/_audit_tanda4.py', encoding='utf-8').read()
REPOS = re.search(r'REPOS = """(.*?)"""', src, re.S).group(1).split()
PORT = re.compile('^- ' + BT + '([^' + BT + ']+)' + BT + ' \\(' + BT + '([^' + BT + ']+)' + BT + '\\) -> ' + BT + '([^' + BT + ']+)' + BT, re.M)
BRANCH = {}
for rp in REPOS:
    o, r = rp.split('/')
    meta = json.load(open('%s/_meta/%s_%s.json' % (CAMP, o, r), encoding='utf-8'))
    BRANCH[rp] = meta.get('default_branch') or meta.get('branch') or 'main'
todo = []
for rp in REPOS:
    o, r = rp.split('/')
    txt = open('%s/dossiers/%s__%s.md' % (CAMP, o, r), encoding='utf-8').read()
    for path, sym, dest in PORT.findall(txt):
        f = '%s/_files/%s_%s__%s' % (CAMP, o, r, path.replace('/', '_'))
        if not os.path.exists(f):
            todo.append((rp, BRANCH[rp], path, f))
print('ficheros a descargar:', len(todo), flush=True)
ok = 0
fail = []
for rp, br, path, f in todo:
    url = 'https://raw.githubusercontent.com/%s/%s/%s' % (rp, br, path)
    rc = subprocess.run(['curl', '-sSL', '--max-time', '25', '-w', '%{http_code}', url, '-o', f],
                        capture_output=True, text=True)
    code = rc.stdout.strip()[-3:]
    if code == '200' and os.path.getsize(f) > 0:
        ok += 1
    else:
        fail.append((rp, path, code))
        if os.path.exists(f): os.remove(f)
print('descargados OK:', ok, flush=True)
print('fallidos:', len(fail), flush=True)
for x in fail: print('   ', x, flush=True)
