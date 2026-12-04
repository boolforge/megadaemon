#!/usr/bin/env python3
"""Control de corpus v2: las lineas de Puerto directo, COMPLETAS.

Mejoras sobre _trap_corpus.py (que solo ve celdas de UN simbolo):

  (a) acepta celdas con 2+ simbolos y comprueba TODOS, no solo el primero;
  (b) marca como SOSPECHA toda celda de simbolo que no sea un identificador
      (prosa) o que se quede sin simbolo, en vez de saltarsela en silencio;
  (c) comprueba ademas el DESTINO contra la lista canonica.

No modifica el control del root: es un fichero aparte.
"""
import os, re, json, time, urllib.request, urllib.error, sys
from concurrent.futures import ThreadPoolExecutor

BT = chr(96)
CAMP = '/workspace/md-root/artifacts/re/campaign'
DOS = os.path.join(CAMP, 'dossiers')
META = os.path.join(CAMP, '_meta')
FILES = os.environ.get('TRAP_CACHE', os.path.join(CAMP, '_files_v2'))
CANON = os.path.join(CAMP, 'RUST-CORE-MODULOS.md')
TOKEN = os.environ.get('GITHUB_TOKEN', '')
Q = re.escape(BT)

# tupla: ruta, celda de simbolos (puede traer 2+), destino
TUP = re.compile(Q + r'([^' + Q + r']+)' + Q + r'\s*\(\s*([^)]*?)\)\s*->\s*' + Q + r'([^' + Q + r']+)' + Q)
IDENT = re.compile(r'^[A-Za-z_][A-Za-z0-9_]*$')

DEF = [
    re.compile(r'\b(?:pub(?:\([^)]*\))?\s+)?(?:default\s+)?(?:async\s+)?(?:unsafe\s+)?(?:extern\s+"[^"]*"\s+)?'
               r'(?:fn|struct|enum|trait|impl|type|const|static|mod|macro_rules!)\s+' + r'([A-Za-z_][A-Za-z0-9_]*)'),
    re.compile(r'^\s*(?:def|class)\s+([A-Za-z_][A-Za-z0-9_]*)', re.M),
    re.compile(r'\b(?:function|const|let|var|class|interface|type|enum)\s+([A-Za-z_][A-Za-z0-9_]*)'),
    re.compile(r'^\s*(?:func|type)\s+([A-Za-z_][A-Za-z0-9_]*)', re.M),
    re.compile(r'\b([A-Za-z_][A-Za-z0-9_]*)\s*(?::=|=)\s*(?:\(|[0-9"\'])'),
]
TRAIT_IMPL = re.compile(r'\bimpl(?:<[^>]*>)?\s+([A-Za-z_][A-Za-z0-9_]*)\s+for\b')


def norm(s): return re.sub(r'[^a-z0-9]', '', s.lower())


def api(url, raw=False):
    req = urllib.request.Request(url)
    if TOKEN: req.add_header('Authorization', 'Bearer ' + TOKEN)
    req.add_header('User-Agent', 'megadaemon-campana-v2')
    for _ in range(3):
        try:
            with urllib.request.urlopen(req, timeout=40) as r:
                d = r.read()
                return d if raw else json.loads(d.decode('utf-8'))
        except urllib.error.HTTPError as e:
            if e.code in (403, 429): time.sleep(5); continue
            if e.code == 404: return None
            time.sleep(1)
        except Exception:
            time.sleep(1)
    return None


def rama(owner, repo):
    f = os.path.join(META, '%s_%s.json' % (owner, repo))
    if os.path.exists(f):
        try:
            b = json.load(open(f, encoding='utf-8')).get('default_branch')
            if b: return b
        except Exception: pass
    d = api('https://api.github.com/repos/%s/%s' % (owner, repo))
    return (d or {}).get('default_branch') or 'main'


def tree(owner, repo):
    f = os.path.join(META, '%s_%s.tree.json' % (owner, repo))
    if os.path.exists(f):
        try:
            d = json.load(open(f, encoding='utf-8'))
            if d.get('tree'): return set(x.get('path','') for x in d['tree'])
        except Exception: pass
    b = rama(owner, repo)
    d = api('https://api.github.com/repos/%s/%s/git/trees/%s?recursive=1' % (owner, repo, b))
    if d and 'tree' in d:
        try:
            json.dump({'sha': d.get('sha'), 'tree': d.get('tree'), 'truncated': d.get('truncated')},
                      open(f, 'w', encoding='utf-8'), ensure_ascii=False)
        except Exception: pass
        return set(x.get('path','') for x in d['tree'])
    return set()


def contenido(owner, repo, branch, ruta):
    f = os.path.join(FILES, '%s__%s__%s' % (owner, repo, ruta.replace('/', '_')))
    if os.path.exists(f):
        return open(f, encoding='utf-8', errors='replace').read()
    d = api('https://raw.githubusercontent.com/%s/%s/%s/%s' % (owner, repo, branch, ruta), raw=True)
    if d is None: return None
    txt = d.decode('utf-8', errors='replace')
    try:
        os.makedirs(FILES, exist_ok=True)
        open(f, 'w', encoding='utf-8').write(txt)
    except Exception: pass
    return txt


def lineas_puerto(txt):
    """lineas de Puerto directo: formato parrafo (una por puerto) y formato bloque (viñetas)"""
    out = []
    for m in re.finditer(r'\*\*Puerto directo:\*\*', txt):
        resto = txt[m.end():]
        bloque = []
        for ln in resto.split('\n'):
            if ln.strip() == '':
                if bloque: break
                continue
            if ln.lstrip().startswith('- '): bloque.append(ln.strip())
            else: bloque.append(ln.strip()); break
        out.extend(bloque)
    return out


def celda_simbolos(celda):
    """divide la celda en simbolos; distingue prosa"""
    if celda is None: return [], 'vacia'
    crudos = [x.strip().strip(BT) for x in celda.split(',')]
    crudos = [x for x in crudos if x]
    if not crudos: return [], 'vacia'
    simb, sospecha = [], []
    for c in crudos:
        if IDENT.match(c): simb.append(c)
        else: sospecha.append(c)
    return simb, ('prosa' if sospecha else ('mixta' if not simb else 'ok'))


def main():
    dosieres = sorted(f for f in os.listdir(DOS) if f.endswith('.md'))
    canon = open(CANON, encoding='utf-8').read()
    tuplas = []; sin_tupla = []
    for fn in dosieres:
        txt = open(os.path.join(DOS, fn), encoding='utf-8').read()
        lineas = lineas_puerto(txt)
        n = 0
        for l in lineas:
            for mm in TUP.finditer(l):
                owner, repo = fn[:-3].split('__', 1)
                simb, estado = celda_simbolos(mm.group(2))
                tuplas.append({'fich': fn, 'repo': owner + '/' + repo, 'owner': owner, 'repof': repo,
                               'ruta': mm.group(1), 'simbolos': simb, 'estado': estado,
                               'dest': mm.group(3), 'linea': l[:150]})
                n += 1
        if lineas and n == 0:
            sin_tupla.append((fn, lineas[0][:150]))
    print('DOSIERES:', len(dosieres), '| TUPLAS extraidas:', len(tuplas), flush=True)
    print('lineas de puerto SIN tupla parseable:', len(sin_tupla), flush=True)
    for x in sin_tupla: print('    ', x[0], '->', x[1])

    repos = sorted(set(t['repo'] for t in tuplas))
    trees = {}
    def get_tree(rp):
        o, r = rp.split('/', 1)
        return rp, tree(o, r)
    with ThreadPoolExecutor(max_workers=6) as ex:
        for rp, s in ex.map(get_tree, repos):
            trees[rp] = s
    print('repos con arbol real:', sum(1 for s in trees.values() if s), '/', len(repos), flush=True)

    # simbolos: descargar los ficheros citados
    cibles = {}
    for t in tuplas:
        if trees.get(t['repo']) and t['ruta'] in trees[t['repo']]:
            t['ruta_ok'] = True
            t['fichero'] = (t['owner'], t['repof'], rama(t['owner'], t['repof']), t['ruta'])
            claves = set()
            for s in t['simbolos']:
                base = s.split('.')[0].split('/')[-1].split('::')[-1]
                claves.add(base)
            for c in claves:
                if c: t.setdefault('bases', []).append(c)
        else:
            t['ruta_ok'] = False
    jobs = {}
    for t in tuplas:
        if t.get('ruta_ok'):
            o, r, b, ruta = t['fichero']
            for base in t.get('bases', []):
                jobs.setdefault((o, r, b, ruta), set()).add(base)
    print('ficheros upstream a bajar:', len(jobs), flush=True)
    cuerpos = {}
    def baja(k):
        o, r, b, ruta = k
        return k, contenido(o, r, b, ruta)
    with ThreadPoolExecutor(max_workers=8) as ex:
        for k, txt in ex.map(baja, list(jobs)):
            cuerpos[k] = txt
    print('ficheros bajados:', sum(1 for v in cuerpos.values() if v is not None), '/', len(jobs), flush=True)

    rutas_mal = []; symb_mal = []; simb_presente = []; sospecha = []; dest_mal = []
    sym_ok = 0; sym_total = 0
    for t in tuplas:
        rp = t['repo']
        if not t.get('ruta_ok'):
            rutas_mal.append((rp, t['ruta'], t['dest']))
        if t['dest'] not in canon:
            dest_mal.append((rp, t['ruta'], t['dest']))
        if t['estado'] != 'ok':
            sospecha.append((rp, t['ruta'], t['estado'], t['linea']))
            continue
        cuerpo = cuerpos.get(t['fichero']) if t.get('ruta_ok') else None
        for s in t['simbolos']:
            sym_total += 1
            base = s.split('.')[0].split('/')[-1].split('::')[-1]
            if cuerpo is None: continue
            definido = False
            for pat in DEF:
                if pat.search(cuerpo) and base in [g for g in pat.findall(cuerpo)]:
                    definido = True; break
            if not definido and any(base == m.group(1) for m in TRAIT_IMPL.finditer(cuerpo)):
                definido = True
            if definido:
                sym_ok += 1
            elif re.search(r'\b' + re.escape(base) + r'\b', cuerpo):
                simb_presente.append((rp, t['ruta'], s))
            elif norm(base) and norm(base) in norm(cuerpo):
                sym_ok += 1
            else:
                symb_mal.append((rp, t['ruta'], s))

    print()
    print('== RESUMEN v2 (corpus entero) ==')
    print('TUPLAS                       :', len(tuplas))
    print('RUTAS inexistentes           :', len(rutas_mal))
    print('SIMBOLOS comprobados         :', sym_ok, '/', sym_total)
    print('SIMBOLOS ausentes            :', len(symb_mal))
    print('SIMBOLOS presentes sin def   :', len(simb_presente))
    print('CELDAS SOSPECHOSAS (prosa/vacias):', len(sospecha))
    print('DESTINOS fuera de la canonica:', len(dest_mal))
    for x in rutas_mal[:40]: print('   RUTA   ', x)
    for x in symb_mal[:40]: print('   SYMBOL ', x)
    for x in sospecha[:40]: print('   SOSPECTA', x)
    for x in dest_mal[:40]: print('   DESTINO', x)
    json.dump({'tuplas': len(tuplas), 'rutas_mal': rutas_mal, 'symb_mal': symb_mal,
               'simb_presente': simb_presente, 'sospecha': sospecha, 'dest_mal': dest_mal,
               'simbolos_ok': sym_ok, 'simbolos_total': sym_total, 'sin_tupla': sin_tupla},
              open(os.path.join(CAMP, '_trap_corpus_v2.json'), 'w', encoding='utf-8'),
              ensure_ascii=False, indent=1)

if __name__ == '__main__':
    main()
