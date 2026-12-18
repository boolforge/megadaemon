#!/usr/bin/env python3
# The report of the audit: one row per body of the parasite.
import json, collections, difflib, os
OUT = 'artifacts/re/audit/tool'
W = '.'

verdicts = json.load(open(OUT + '/verdicts.json'))
reviews = {}
if os.path.exists(OUT + '/reviews.json'):
    for r in json.load(open(OUT + '/reviews.json')):
        reviews.setdefault(r['rpc'], r)
bodies_src = open(W + '/rust-core/src/antigravity_port/llm_bodies.rs', encoding='utf-8').read()

def line_of(fn):
    needle = 'pub(super) fn llm_body_' + fn + '('
    idx = bodies_src.find(needle)
    if idx < 0:
        return None
    return bodies_src[:idx].count(chr(10)) + 1

def body_text(fn):
    needle = 'pub(super) fn llm_body_' + fn + '('
    idx = bodies_src.find(needle)
    if idx < 0:
        return ''
    start = bodies_src.rfind('/// The RPC ', 0, idx)
    end = bodies_src.find(chr(10) + '/// The RPC ', idx)
    if end < 0:
        end = len(bodies_src)
    return bodies_src[start:end].rstrip() + chr(10)

def proposed(fn, v):
    exp = v['expected']
    name = 'llm_body_' + fn
    if exp['type'] != 'err':
        return ''
    body = []
    body.append('pub(super) fn ' + name + '(')
    body.append('    engine: &Engine,')
    body.append('    request: REQUEST,')
    body.append(') -> Result<RESPONSE, PortError> {')
    body.append('    Err(PortError {')
    body.append('        message: ' + json.dumps(exp['message']) + '.to_string(),')
    body.append('    })')
    body.append('}')
    return chr(10).join(body) + chr(10)

rows = []
for v in verdicts:
    fn = v['fn']
    line = line_of(fn)
    src = body_text(fn)
    rev = reviews.get(v['rpc'])
    reviewer = None
    if rev:
        raw = rev.get('raw', '')
        if 'VERDICT: YES' in raw:
            verdict_txt = 'YES'
        elif 'VERDICT: NO' in raw:
            verdict_txt = 'NO'
        else:
            verdict_txt = 'UNREADABLE'
        fix_line = ''
        for ln in raw.split(chr(10)):
            if ln.strip().startswith('LINE:'):
                fix_line = ln.strip()[:400]
        if verdict_txt == 'UNREADABLE':
            # A TIER THAT DID NOT ANSWER IS NOT A REVIEW.
            rev = None
        else:
            reviewer = dict(provider=rev.get('provider'), verdict=verdict_txt, line=fix_line, raw=raw[:600])
    diff = ''
    if v['defect'] and v['defect'] not in ('none', 'the-original-panics'):
        prop = proposed(fn, v)
        if prop and src:
            diff = chr(10).join(difflib.unified_diff(src.split(chr(10)), prop.split(chr(10)),
                fromfile='rust-core/src/antigravity_port/llm_bodies.rs (current)',
                tofile='rust-core/src/antigravity_port/llm_bodies.rs (proposed)',
                lineterm=''))
    rows.append(dict(
        rpc=v['rpc'], method=v['method'], body='llm_body_' + fn,
        file='rust-core/src/antigravity_port/llm_bodies.rs', line=line,
        corpus_kind=v['corpus_kind'], verdict=v['verdict'], defect=v['defect'],
        expected_answer=v['expected'], produced=v['produced'],
        corpus_error_message=v.get('corpus_error'),
        corpus_error_message_verbatim=v.get('corpus_verbatim'),
        corpus_bytes_len=v.get('bytes_len'), corpus_sha256=v.get('sha256'),
        state_dependent=v.get('state_dependent'),
        reviewer=reviewer, fix_diff=diff or None,
        body_source=src))

json.dump(rows, open(OUT + '/port_audit_rows.json', 'w'), indent=1)
print('rows:', len(rows))
print(collections.Counter(r['verdict'] for r in rows))
print(collections.Counter(r['defect'] for r in rows))
print('reviewed by a free tier:', sum(1 for r in rows if r['reviewer']))
