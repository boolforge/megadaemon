import io, json, re, os
BT = chr(96)
D = '/workspace/md-root/artifacts/re/campaign/dossiers'
PORTS = json.load(open('/workspace/md-root/artifacts/re/campaign/_ports_tanda8_ports.json'))
LICV = json.load(open('/workspace/md-root/artifacts/re/campaign/_lic8/veredicto.json'))

MIT = '- **Licencia MIT**: permiso de copia claro; **puerto directo** a rust-core/src/, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).'
APACHE = '- **Licencia Apache-2.0**: permiso de copia claro; **puerto directo** a rust-core/src/, con la cabecera NOTICE, el aviso de licencia y la declaracion de modificacion (patron docs/ACP_VENDOR_LICENSE.md).'
GPL = '- **Licencia GPL-3.0**: **puerto directo** a rust-core/src/ permitido; el fichero portado conserva la cabecera GPL-3.0 y su aviso, y el conjunto enlazado queda copyleft (hay que decirlo en la licencia del daemon).'
AGPL = '- **Licencia AGPL-3.0**: **puerto directo** a rust-core/src/ permitido; el fichero portado conserva la cabecera AGPL y su aviso, y el conjunto enlazado queda copyleft tambien por la red (hay que decirlo en la licencia del daemon).'
FSL = '- **Licencia FSL-1.1 (source-available, no OSI)**: uso con condiciones y paso a ALv2 dos anos despues de cada version; hay que leer el fichero LICENSE.md antes de portar. La idea se puede reimplementar sin depender de la cesion de derechos.'
NOLIC = '- **Sin fichero LICENSE en la raiz**: no hay cesion de derechos, asi que **no hay permiso de copiar**; el puerto pratico es **reimplementar** la idea (200-400 lineas por idea) en rust-core/src/, citando la ruta upstream como referencia.'

CUSTOM = {
  'basketikun__chatgpt2api': '- **Licencia MIT**: permiso de copia claro; **puerto directo** a rust-core/src/, con la atribucion en el aviso de licencias del daemon. El README anade un descargo de uso propio (no comercial, no automatizado a escala): es condicion del proyecto, no de la licencia.',
}

def lic_line(slug):
    if slug in CUSTOM: return CUSTOM[slug]
    v = LICV.get(slug, 'SIN FICHERO EN RAIZ')
    if v == 'MIT': return MIT
    if v == 'Apache-2.0': return APACHE
    if v == 'GPL-3.0': return GPL
    if v == 'AGPL-3.0': return AGPL
    if v == 'FSL': return FSL
    return NOLIC

NOPERM = {'Waizor1__ai-exit-guard','tjentic__tjentic','matthewjameswatkins1978-cyber__lantern-keeper','NiceLikeTryce__Codex-Lite','barnerylabs__siwc','rasvetovvv__jarvis','Suryansh-Dey__llms-client'}

REPL = 'El puerto a rust-core/src/ es directo, con la atribucion en el aviso de licencias del daemon.'
BAD = [
  'Aun asi, la regla del proyecto (documentar, no copiar) manda: aqui se documentan **ideas**, no se transcriben ficheros.',
  'Aun asi, la regla del proyecto sigue mandando: se documenta la *idea* (marcadores + taxonomia), no se copia el fichero.',
  'Aun asi, la regla del proyecto manda: aqui se documentan ideas, no se transcribe codigo.',
  'Aun asi, la regla del proyecto manda: aqui se documentan ideas, no se transcribe código.',
  'Aun asi, la regla del proyecto (documentar, no copiar) se mantiene.',
  'la regla del proyecto (documentar, no copiar) se mantiene.',
  'Aun asi, la regla del proyecto del jefe manda: aqui se documentan **ideas**, no se transcribe codigo.',
  'Aqui solo se documentan ideas.',
  'se documentan ideas, no codigo.',
  'se documentan ideas, no código.',
  'sin friccion legal; la regla del proyecto (documentar, no copiar) se mantiene.',
]

done = []
lic_out = {}
for slug, ports in PORTS.items():
    f = os.path.join(D, slug + '.md')
    s = io.open(f, encoding='utf-8').read()
    if '**Puerto directo:**' in s:
        s = re.sub(r'\n\*\*Puerto directo:\*\*\n(?:\n- .*\n)+', '\n', s, flags=re.M)
    for b in BAD:
        s = s.replace(b, REPL)
    line = lic_line(slug)
    s2, n = re.subn(r'^- \*\*(?:Licencia|Sin licencia|SIN licencia|Licencias)[^\n]*$', lambda m: line, s, count=1, flags=re.M)
    if n == 0:
        s2 = re.sub(r'^- \*\*Sin fichero LICENSE[^\n]*$', lambda m: line, s, count=1, flags=re.M)
        n = 1 if s2 != s else 0
    if n == 0:
        s2 = s.replace('## Riesgos', line + chr(10) + chr(10) + '## Riesgos', 1)
    s = s2
    block = ['', '**Puerto directo:**', '']
    for path, sym, dest in ports:
        extra = ' (reimplementar: el upstream no tiene LICENSE en la raiz, asi que no hay permiso de copiar)' if slug in NOPERM else ''
        block.append('- ' + BT + path + BT + ' (' + BT + sym + BT + ') -> ' + BT + dest + BT + '.' + extra)
    block.append('')
    marker = chr(10) + '## Riesgos'
    assert marker in s, slug
    s = s.replace(marker, chr(10).join(block) + marker, 1)
    io.open(f, 'w', encoding='utf-8').write(s)
    lic_out[slug] = line
    done.append(slug)

json.dump({'ports': PORTS, 'lic': lic_out}, open('/workspace/md-root/artifacts/re/campaign/_ports_tanda8.json','w'), ensure_ascii=False, indent=1)
print('APLICADOS', len(done))