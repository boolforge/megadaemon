#!/usr/bin/env python3
"""Verificacion de las lineas de Puerto directo de los dosieres de la campana.

Para cada dosier se extraen las tuplas (ruta upstream, simbolo, destino) y:
  - la ruta se comprueba contra el ARBOL REAL del repo (GitHub API);
  - si el fichero upstream ya esta descargado en _files/, el simbolo se
    comprueba dentro de el.
Informe: rutas inexistentes y simbolos rotos.
"""
import os, re, json, sys, time, urllib.request, urllib.error

BT = chr(96)
CAMP = '/workspace/md-root/artifacts/re/campaign'
DOS = os.path.join(CAMP, 'dossiers')
META = os.path.join(CAMP, '_meta')
FILES = os.path.join(CAMP, '_files')
TOKEN = os.environ.get('GITHUB_TOKEN', '')

Q = re.escape(BT)
TUP = re.compile(Q + r'([^' + Q + r']+)' + Q + r'\s*\(\s*' + Q + r'([^' + Q + r']+)' + Q
                 + r'\s*\)\s*->\s*' + Q + r'([^' + Q + r']+)' + Q)


def norm(s):
    return re.sub(r'[^a-z0-9]', '', s.lower())


def api(url):
    req = urllib.request.Request(url)
    if TOKEN:
        req.add_header('Authorization', 'Bearer ' + TOKEN)
    req.add_header('User-Agent', 'megadaemon-campana')
    with urllib.request.urlopen(req, timeout=30) as r:
        return json.loads(r.read().decode('utf-8'))


def get_tree(owner, repo):
    """Arbol recursivo del repo en su RAMA POR DEFECTO.

    La cache se indexa por repo, pero el arbol depende de la rama: si la cache
    guarda el arbol de una rama secundaria (main en un repo cuyo default es
    v2-dev), las rutas que SI existen dan por rotas y las que no existen dan
    por buenas. Por eso el cache guarda la rama y se invalida cuando la rama
    por defecto de la API no coincide.
    """
    cache = os.path.join(META, '%s_%s.tree.json' % (owner, repo))
    rama_api = rama_por_defecto(owner, repo)
    if os.path.exists(cache):
        try:
            d = json.load(open(cache, encoding='utf-8'))
            if d.get('tree') and d.get('branch') == rama_api:
                return set(x.get('path', '') for x in d['tree'])
        except Exception:
            pass
    url = 'https://api.github.com/repos/%s/%s/git/trees/%s?recursive=1' % (owner, repo, rama_api)
    for _ in range(3):
        try:
            d = api(url)
            if 'tree' in d:
                json.dump({'sha': d.get('sha'), 'url': d.get('url'), 'tree': d.get('tree'),
                           'truncated': d.get('truncated'), 'branch': rama_api},
                          open(cache, 'w', encoding='utf-8'), ensure_ascii=False)
                return set(x.get('path', '') for x in d['tree'])
        except urllib.error.HTTPError as e:
            if e.code in (403, 429):
                time.sleep(3)
                continue
            if e.code == 404:
                return set()
        except Exception:
            time.sleep(1)
    return set()


def rama_por_defecto(owner, repo):
    """La rama por defecto REAL segun la API (no un 'main' supuesto)."""
    meta = os.path.join(META, '%s_%s.json' % (owner, repo))
    rama = None
    if os.path.exists(meta):
        try:
            rama = json.load(open(meta, encoding='utf-8')).get('default_branch')
        except Exception:
            rama = None
    if rama:
        return rama
    try:
        return api('https://api.github.com/repos/%s/%s' % (owner, repo)).get('default_branch') or 'main'
    except Exception:
        return 'main'


def main():
    dosieres = sorted(f for f in os.listdir(DOS) if f.endswith('.md'))
    total = 0
    rutas_mal = []
    symb_mal = []
    symb_ok = 0
    sin_arbol = []
    plantillas = []
    dos_en_una = []
    con_arbol = 0
    for i, fn in enumerate(dosieres):
        owner, repo = fn[:-3].split('__', 1)
        txt = open(os.path.join(DOS, fn), encoding='utf-8').read()
        tuplas = TUP.findall(txt)
        if not tuplas:
            continue
        paths = get_tree(owner, repo)
        if paths:
            con_arbol += 1
        else:
            sin_arbol.append(owner + '/' + repo)
        for ruta, sym, dest in tuplas:
            total += 1
            if paths:
                existe = ruta in paths or any(p.startswith(ruta.rstrip('/') + '/') for p in paths)
                if not existe and '<' in ruta:
                    patron = '^' + re.sub(r'<[^>]+>', '[^/]+', re.escape(ruta).replace(r'\<', '<').replace(r'\>', '>')) + '$'
                    existe = any(re.match(patron, p) for p in paths)
                    if existe:
                        plantillas.append((owner + '/' + repo, ruta, dest))
                if not existe:
                    rutas_mal.append((owner + '/' + repo, ruta, dest))
                elif ruta.count(' / ') or ' + ' in ruta:
                    dos_en_una.append((owner + '/' + repo, ruta, dest))
            f = os.path.join(FILES, '%s_%s__%s' % (owner, repo, ruta.replace('/', '_')))
            if os.path.exists(f):
                cuerpo = open(f, encoding='utf-8', errors='replace').read()
                base = re.sub(r'<.*?>', '', sym).split('/')[0].split('::')[-1].strip()
                nb = norm(base)
                if base and base in cuerpo:
                    symb_ok += 1
                elif nb and nb in norm(cuerpo):
                    symb_ok += 1
                else:
                    symb_mal.append((owner + '/' + repo, ruta, sym))
        if (i + 1) % 25 == 0:
            print('  ...%d/%d dosieres, %d tuplas, %d rutas rotas' % (i + 1, len(dosieres), total, len(rutas_mal)), flush=True)
    print('')
    print('DOSIERES ANALIZADOS      :', len(dosieres))
    print('TUPLAS DE PUERTO         :', total)
    print('CON ARBOL UPSTREAM       :', con_arbol, '| sin arbol:', len(sin_arbol))
    print('RUTAS INEXISTENTES       :', len(rutas_mal))
    for x in rutas_mal:
        print('     ', x[0], '->', x[1], '=>', x[2])
    print('RUTAS CON PLANTILLA <..> (resueltas por comodin):', len(plantillas))
    print('CELDA CON DOS RUTAS JUNTAS :', len(dos_en_una))
    for x in dos_en_una:
        print('     ', x[0], '->', x[1])
    print('SIMBOLOS VERIFICADOS     :', symb_ok)
    print('SIMBOLOS NO ENCONTRADOS  :', len(symb_mal))
    for x in symb_mal:
        print('     ', x[0], '->', x[1], '(' + BT + x[2] + BT + ')')
    if sin_arbol:
        print('SIN ARBOL (no verificables):', ', '.join(sin_arbol[:40]))
    json.dump({'tuplas': total, 'rutas_mal': rutas_mal, 'symb_mal': symb_mal,
               'symb_ok': symb_ok, 'sin_arbol': sin_arbol, 'plantillas': plantillas, 'dos_en_una': dos_en_una},
              open(os.path.join(CAMP, '_trap_corpus.json'), 'w', encoding='utf-8'),
              ensure_ascii=False, indent=1)


if __name__ == '__main__':
    main()
