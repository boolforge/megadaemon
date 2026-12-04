import io, json, re, os
mine = io.open('_mine.txt', encoding='utf-8').read().split()
LICV = json.load(open('_lic8/veredicto.json', encoding='utf-8'))
req = ['## Que es','## Stack','## Arquitectura','## Las tres mejores ideas','## Qué podría tomar MegaDaemon','## Riesgos']
probs = []
verdict = {}
for m in mine:
    t = io.open('dossiers/' + m + '.md', encoding='utf-8').read()
    for q in req:
        if q not in t: probs.append((m, q))
    if not re.match(r'^# \S+/\S+\n', t): probs.append((m, 'titulo'))
    if not re.search(r'^- URL: https://github\.com/\S+$', t, re.M): probs.append((m, 'url'))
    if not re.search(r'^- License: .+ \| Language: .+ \| Stars: .+ \| Last push: .+$', t, re.M): probs.append((m, 'meta'))
    if not re.search(r'^- Size: .+ files', t, re.M): probs.append((m, 'size'))
    if t.count('*Por que es buena:*') < 3: probs.append((m, '3-ideas'))
    if t.count('**Puerto directo:**') != 1: probs.append((m, 'bloque-puerto'))
    if len(re.findall(r'^- `[^`]+` \(`[^`]+`\) -> `rust-core/src/[^`]+\.rs`', t, re.M)) != 3: probs.append((m, '3-lineas-puerto'))
    if chr(96)*3 in t: probs.append((m, 'fence'))
    lic = re.search(r'^- \*\*(Licencia|Sin fichero LICENSE)[^\n]*$', t, re.M)
    verdict[m] = lic.group(0)[:120] if lic else 'SIN VEREDICTO'
print('ficheros:', len(mine), 'PROBLEMAS:', len(probs))
for x in probs[:15]: print('   ', x)
print('--- veredicto por dosier ---')
for m in mine:
    print(f'{m:46s} {LICV.get(m,"?"):16s} {verdict[m][:88]}')
import collections
print('--- reparto de veredictos ---')
print(collections.Counter(v.split(':')[0][:40] for v in verdict.values()))