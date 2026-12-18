#!/usr/bin/env python3
# THE VERDICT OF EVERY BODY, byte-accurate:
#   - the refused bodies: the message of the port against the message of
#     the corpus (verbatim),
#   - the answered bodies: the fields that are ON THE WIRE (read from the
#     bytes of the corpus, not from the decoded fields: the decoder shows
#     the default of an absent field) and the value of every field.
import json, collections, sys
sys.path.insert(0, 'artifacts/re/audit/tool')
import proto

OUT = 'artifacts/re/audit/tool'
cases = {c['rpc']: c for c in json.load(open(OUT + '/cases.json'))}
actual = {a['rpc']: a for a in json.load(open(OUT + '/actual.json'))}
rows = json.load(open('./artifacts/re/oracle/expected.json'))['rows']
corpus = {r['rpc']: r for r in rows}
FIELDS = proto.contract_fields()

CODES = ('invalid_argument', 'unimplemented', 'internal', 'not_found', 'already_exists',
         'failed_precondition', 'permission_denied', 'unavailable', 'data_loss',
         'resource_exhausted', 'aborted', 'out_of_range', 'canceled', 'deadline_exceeded', 'unknown')

def strip_code(msg):
    for code in CODES:
        if msg.startswith(code + ': '):
            return msg[len(code) + 2:]
    return msg

def on_the_wire(value):
    if value is None:
        return False
    if isinstance(value, (list, dict)) and len(value) == 0:
        return False
    return True

def compare_fields(rpc, want, have):
    # THE FIELDS ON THE WIRE: the bytes of the corpus against the answer
    # of the port.
    row = corpus.get(rpc)
    rtype = proto.response_type(rpc.split('/')[-1])
    numbers = FIELDS.get(rtype, {}) if rtype else {}
    wire = proto.fields_on_the_wire(row.get('bytes_hex') or '') if row else None
    if wire is None or not numbers:
        return ('equivalent' if want == have else 'different'), 'the fields are compared by their value'
    want = want if isinstance(want, dict) else {}
    have = have if isinstance(have, dict) else {}
    missing = []
    extra = []
    for name, number in numbers.items():
        if number is None:
            continue
        in_corpus = number in wire
        in_port = name in have and on_the_wire(have[name])
        if in_corpus and not in_port:
            missing.append(name)
        if in_port and not in_corpus:
            extra.append(name)
    values = []
    for name in set(list(want.keys()) + list(have.keys())):
        w = want.get(name)
        h = have.get(name)
        w_wire = on_the_wire(w)
        h_wire = on_the_wire(h)
        if not w_wire and not h_wire:
            continue
        if w_wire != h_wire or w != h:
            values.append(name)
    if missing or extra:
        return 'different', 'the fields on the wire: missing ' + ','.join(missing) + ' / extra ' + ','.join(extra)
    if values:
        return 'different', 'the value of the fields: ' + ','.join(values)
    return 'equivalent', 'the fields are the same'

rows_out = []
classes = collections.Counter()
for rpc, c in cases.items():
    got = actual.get(rpc)
    exp = c['expected']
    verdict, defect, produced = 'AGREE', None, None
    detail = ''
    if got is None:
        verdict, defect, produced = 'MISSING', 'the-body-is-not-wired', None
    elif exp['type'] == 'err':
        if got['kind'] == 'ok':
            verdict, defect = 'DIVERGENT', 'answers-where-the-original-refuses'
            produced = 'OK ' + json.dumps(got.get('value'), ensure_ascii=False)[:220]
        elif got['kind'] == 'panic':
            verdict, defect, produced = 'DIVERGENT', 'the-body-panics', 'PANIC'
        elif got['message'] == exp['message']:
            verdict, produced = 'AGREE', got['message']
        elif strip_code(got['message']) == exp['message']:
            verdict, defect = 'DIVERGENT', 'the-code-prefix-is-missing'
            produced = got['message']
        elif strip_code(exp['message']) == got['message']:
            verdict, defect = 'DIVERGENT', 'the-code-prefix-is-extra'
            produced = got['message']
        else:
            verdict, defect = 'DIVERGENT', 'a-different-message'
            produced = got['message']
    elif exp['type'] == 'ok':
        if got['kind'] == 'err':
            verdict, defect = 'DIVERGENT', 'refuses-where-the-original-answers'
            produced = 'ERR ' + got['message'][:220]
        elif got['kind'] == 'panic':
            verdict, defect, produced = 'DIVERGENT', 'the-body-panics', 'PANIC'
        else:
            state, detail = compare_fields(rpc, exp['value'], got['value'])
            if state == 'equivalent':
                verdict, produced = 'AGREE', json.dumps(got['value'], ensure_ascii=False)[:220]
            else:
                verdict, defect = 'DIVERGENT', 'different-fields'
                produced = json.dumps(got['value'], ensure_ascii=False)[:300]
    else:
        verdict, defect = 'NO-EQUIVALENCE', 'the-original-panics'
        produced = got['kind']
    classes[defect or 'none'] += 1
    rows_out.append(dict(rpc=rpc, method=c['method'], fn=c['fn'], corpus_kind=c['kind'],
                         verdict=verdict, defect=defect, detail=detail,
                         expected=exp, produced=produced,
                         corpus_error=c.get('corpus_error'),
                         corpus_verbatim=c.get('corpus_verbatim'),
                         bytes_len=c.get('bytes_len'), sha256=c.get('sha256'),
                         state_dependent=c.get('state_dependent')))

json.dump(rows_out, open(OUT + '/verdicts.json', 'w'), indent=1)
print('bodies audited:', len(rows_out))
print('verdicts:', dict(collections.Counter(r['verdict'] for r in rows_out)))
print('classes:', dict(classes))
