import os, re, json
BT = chr(96)
CAMP = '/workspace/md-root/artifacts/re/campaign'
src = open(CAMP + '/_audit_tanda4.py', encoding='utf-8').read()
REPOS = re.search(r'REPOS = """(.*?)"""', src, re.S).group(1).split()
PORT = re.compile('^- ' + BT + '([^' + BT + ']+)' + BT + ' \\(' + BT + '([^' + BT + ']+)' + BT + '\\) -> ' + BT + '([^' + BT + ']+)' + BT + '(?:\s\\(.*\\))?\\.', re.M)
tot = 0; ruta_mal = []; sym_ok = 0; sym_norm = 0; norm_list = []; sym_mal = []; sin_fich = []
for rp in REPOS:
    owner, repo = rp.split('/')
    txt = open('%s/dossiers/%s__%s.md' % (CAMP, owner, repo), encoding='utf-8').read()
    tree = json.load(open('%s/_meta/%s_%s.tree.json' % (CAMP, owner, repo), encoding='utf-8'))
    paths = set(x.get('path', '') for x in tree.get('tree', []))
    for path, sym, dest in PORT.findall(txt):
        tot += 1
        existe = path in paths or any(p.startswith(path.rstrip('/') + '/') for p in paths)
        if not existe:
            ruta_mal.append((rp, path)); continue
        f = '%s/_files/%s_%s__%s' % (CAMP, owner, repo, path.replace('/', '_'))
        if not os.path.exists(f):
            sin_fich.append((rp, path, sym)); continue
        cuerpo = open(f, encoding='utf-8', errors='replace').read()
        base = re.sub(r'<.*?>', '', sym).split('/')[0].split('::')[-1].strip()
        if not base:
            continue
        norm = lambda s: re.sub(r'[^a-z0-9]', '', s.lower())
        nb = norm(base)
        ncuerpo = norm(cuerpo)
        if base in cuerpo:
            sym_ok += 1
        elif nb and nb in ncuerpo:
            sym_norm += 1
            norm_list.append((rp, path, sym))
        else:
            sym_mal.append((rp, path, sym))
print('LINEAS DE PUERTO de mis 42 dosieres:', tot)
print('  rutas inexistentes en el arbol upstream  :', len(ruta_mal))
for x in ruta_mal: print('     ', x)
print('  simbolos VERIFICADOS en el fichero baja:', sym_ok)
print('  simbolos LITERALES en el fichero          :', sym_ok)
print('  simbolos verificados NORMALIZADOS (CamelCase):', sym_norm)
print('  simbolos NO encontrados en el fichero :', len(sym_mal))
for x in sym_mal: print('     ', x)
print('  sin fichero descargado (no verificables):', len(sin_fich))