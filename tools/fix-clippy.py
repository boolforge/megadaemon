#!/usr/bin/env python3
"""fix-clippy: apply the mechanical fixes that clippy itself proposes.

MEASURED (2026-12-06): the CI job `calidad` runs
`cargo clippy --release --all-targets -- -D warnings` and its log carries, for
every warning, the EXACT span and the EXACT replacement that clippy suggests
(`help: change this to: ...`).  Those suggestions are safe by construction, so
they can be applied without a Rust toolchain: parse the log, verify the source
line, replace the marked span.

Only the lints whose suggestion IS the text that goes in the span are applied
(the WHITE list below).  Everything else is left to a human.

uso:
    python3 tools/fix-clippy.py <log-del-ci> [--dry-run]
    gh run download <run> --log | python3 tools/fix-clippy.py -

Por que no `cargo clippy --fix`: este repositorio se corrige desde un entorno
SIN toolchain de Rust (el CI es el unico oraculo).  Con el log se trabaja igual.
"""
import argparse
import collections
import os
import re
import sys

WHITE = {
    'redundant_closure', 'needless_borrow', 'unnecessary_cast', 'manual_div_ceil',
    'manual_is_multiple_of', 'unnecessary_to_owned', 'useless_format',
    'format_in_format', 'manual_strip', 'manual_find', 'manual_contains',
    'needless_bool', 'redundant_field_names', 'manual_split_once',
    'single_char_pattern', 'implicit_saturating_sub', 'needless_late_init',
    'unnecessary_literal_unwrap', 'redundant_pattern_matching',
}

NUEVO = {
    'is_multiple_of', 'div_ceil', 'to_string', 'as_slice', 'find',
    'strip_prefix', 'split_once', 'contains', 'replacen', 'trim_start_matches',
    'starts_with', 'ends_with', 'to_owned', 'map_or_else',
}


def bloques(log):
    """Los bloques de un aviso de rustc/clippy."""
    out = []
    cur = None
    for linea in log.split(chr(10)):
        m = re.match(r'^(error|warning)(?:\[([^\]]*)\])?: (.*)$', linea)
        if m:
            cur = {'msg': m.group(3), 'body': []}
            out.append(cur)
            continue
        if cur is not None:
            cur['body'].append(linea)
    return out


def candidatos(log):
    """Los avisos con sugerencia aplicable: fichero, linea, span y texto."""
    out = []
    for b in bloques(log):
        cuerpo = b['body']
        if not cuerpo:
            continue
        m = re.match(r'\s*--> ([^:]+):(\d+):(\d+)$', cuerpo[0])
        if not m:
            continue
        fichero, linea, col = m.group(1), int(m.group(2)), int(m.group(3))
        largo = 0
        for bl in cuerpo[:8]:
            mm = re.search(r'\^+', bl)
            if mm:
                largo = len(mm.group(0))
                break
        if not largo:
            continue
        texto = chr(10).join(cuerpo)
        lm = re.search(r'index\.html#([a-z_]+)', texto)
        lint = lm.group(1) if lm else None
        if lint not in WHITE:
            continue
        sug = None
        hm = re.search(r'help: (.*)$', texto, re.M)
        if hm:
            encontrados = re.findall(r'`([^`]*)`', hm.group(1))
            if encontrados:
                sug = encontrados[-1]
        if sug is None:
            continue
        out.append({'file': fichero, 'line': linea, 'start': col - 1,
                    'end': col - 1 + largo, 'sug': sug, 'lint': lint})
    return out


def aplicar(cands, raiz, seco):
    """Aplica las sugerencias verificando el codigo fuente."""
    por_fichero = collections.defaultdict(list)
    vistos = set()
    for c in cands:
        clave = (c['file'], c['line'], c['start'], c['end'], c['sug'])
        if clave in vistos:
            continue
        vistos.add(clave)
        por_fichero[c['file']].append(c)
    hechos = 0
    omitidos = []
    for fichero, cs in por_fichero.items():
        ruta = os.path.join(raiz, fichero)
        if not os.path.exists(ruta):
            continue
        lineas = open(ruta, encoding='utf-8').read().split(chr(10))
        for c in sorted(cs, key=lambda c: (-c['line'], -c['start'])):
            li = c['line'] - 1
            if li < 0 or li >= len(lineas):
                omitidos.append((fichero, c['line'], 'fuera de rango'))
                continue
            linea = lineas[li]
            st, en = c['start'], c['end']
            if st < 0 or en > len(linea):
                omitidos.append((fichero, c['line'], 'span'))
                continue
            antes = linea[st:en]
            if not antes.strip():
                omitidos.append((fichero, c['line'], 'span vacio'))
                continue
            tb = set(re.findall(r'[A-Za-z_][A-Za-z0-9_]*', antes))
            ts = set(re.findall(r'[A-Za-z_][A-Za-z0-9_]*', c['sug'])) - NUEVO
            if ts and not ts.issubset(tb):
                omitidos.append((fichero, c['line'], 'no encaja'))
                continue
            lineas[li] = linea[:st] + c['sug'] + linea[en:]
            hechos += 1
        if not seco:
            open(ruta, 'w', encoding='utf-8').write(chr(10).join(lineas))
    return hechos, omitidos


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('log', help='el log del CI (o - para la entrada estandar)')
    ap.add_argument('--raiz', default='rust-core', help='la raiz del crate')
    ap.add_argument('--dry-run', action='store_true')
    args = ap.parse_args()
    texto = sys.stdin.read() if args.log == '-' else open(args.log, errors='ignore').read()
    cands = candidatos(texto)
    print('avisos con sugerencia aplicable: %d' % len(cands))
    for k, v in collections.Counter(c['lint'] for c in cands).most_common():
        print('  %4d %s' % (v, k))
    hechos, omitidos = aplicar(cands, args.raiz, args.dry_run)
    print('aplicados: %d - omitidos: %d' % (hechos, len(omitidos)))
    for o in omitidos[:20]:
        print('  omitido %s' % (o,))
    return 0


if __name__ == '__main__':
    sys.exit(main())