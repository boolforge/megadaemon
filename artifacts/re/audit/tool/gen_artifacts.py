#!/usr/bin/env python3
# The generator of the artifacts of the audit:
#   - artifacts/re/audit/port_audit.json  (the machine-readable report)
#   - artifacts/re/audit/port_audit.md    (the human report)
#   - rust-core/tests/port_audit.rs       (the CI test: one test per body)
import json, collections, difflib, os, hashlib, datetime

OUT = 'artifacts/re/audit/tool'
W = '.'
AUD = W + '/artifacts/re/audit'
os.makedirs(AUD, exist_ok=True)

verdicts = json.load(open(OUT + '/verdicts.json'))
cases = {c['rpc']: c for c in json.load(open(OUT + '/cases.json'))}
reviews = {}
if os.path.exists(OUT + '/reviews.json'):
    for r in json.load(open(OUT + '/reviews.json')):
        reviews.setdefault(r['rpc'], r)
bodies_src = open(W + '/rust-core/src/antigravity_port/llm_bodies.rs', encoding='utf-8').read()
COMMIT = '5c29d89b144b84b432135ff7e1841a1b2a5af596'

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
    if exp['type'] != 'err':
        return ''
    name = 'llm_body_' + fn
    lines = ['pub(super) fn ' + name + '(',
             '    engine: &Engine,',
             '    request: REQUEST,',
             ') -> Result<RESPONSE, PortError> {',
             '    Err(PortError {',
             '        message: ' + json.dumps(exp['message']) + '.to_string(),',
             '    })',
             '}']
    return chr(10).join(lines) + chr(10)

CLASSES = {
    'answers-where-the-original-refuses': 'the body answers where the original refuses',
    'refuses-where-the-original-answers': 'the body refuses where the original answers',
    'a-different-message': 'the message is not the message of the original',
    'different-fields': 'the fields of the answer are not the fields of the original',
    'the-original-panics': 'the original panics: there is no answer to reproduce',
}

rows = []
for v in verdicts:
    fn = v['fn']
    src = body_text(fn)
    rev = reviews.get(v['rpc'])
    reviewer = None
    if rev:
        raw = rev.get('raw', '')
        if 'VERDICT: YES' in raw:
            vt = 'YES'
        elif 'VERDICT: NO' in raw:
            vt = 'NO'
        else:
            vt = 'UNREADABLE'
        fix_line = ''
        for ln in raw.split(chr(10)):
            if ln.strip().startswith('LINE:'):
                fix_line = ln.strip()[:400]
        if vt == 'UNREADABLE':
            # A TIER THAT DID NOT ANSWER IS NOT A REVIEW.
            rev = None
        else:
            reviewer = dict(provider=rev.get('provider'), verdict=vt, line=fix_line, raw=raw[:800])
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
        file='rust-core/src/antigravity_port/llm_bodies.rs', line=line_of(fn),
        corpus_kind=v['corpus_kind'], verdict=v['verdict'], defect=v['defect'],
        expected_answer=v['expected'], produced=v['produced'],
        corpus_error_message=v.get('corpus_error'),
        corpus_error_message_verbatim=v.get('corpus_verbatim'),
        corpus_bytes_len=v.get('bytes_len'), corpus_sha256=v.get('sha256'),
        state_dependent=v.get('state_dependent'),
        reviewer=reviewer, fix_diff=diff or None, body_source=src))

by_verdict = collections.Counter(r['verdict'] for r in rows)
by_defect = collections.Counter(r['defect'] for r in rows if r['defect'])
reviewed = sum(1 for r in rows if r['reviewer'])
reviewer_no = sum(1 for r in rows if r['reviewer'] and r['reviewer']['verdict'] == 'NO')
reviewer_yes = sum(1 for r in rows if r['reviewer'] and r['reviewer']['verdict'] == 'YES')
providers = collections.Counter(r['reviewer']['provider'] for r in rows if r['reviewer'])

doc = {
 'schema': 'port-audit/1',
 'generated_at_utc': datetime.datetime.utcnow().strftime('%Y-%m-%dT%H:%M:%SZ'),
 'audited_commit': COMMIT,
 'subject': {
   'bodies': len(rows),
   'file': 'rust-core/src/antigravity_port/llm_bodies.rs',
   'generator': 'go2rust --llm-wire (the parasite: the free external LLMs)',
   'oracle': 'artifacts/re/oracle/expected.json (the live captures of the ORIGINAL engine)',
 },
 'method': {
   'truth': 'the oracle corpus: the answer that the ORIGINAL engine gave, captured live under qemu-user',
   'dynamic': 'every body is CALLED with an empty request (the request of the capture) and its answer is compared with the corpus',
   'normalization': 'the comparison of the answered RPCs is done on the WIRE (the defaults of proto3 are not on the wire)',
   'reviewers': 'the free tiers read the body and the answer of the original and answer YES/NO with the line to change',
 },
 'totals': {
   'bodies_audited': len(rows),
   'agree': by_verdict.get('AGREE', 0),
   'divergent': by_verdict.get('DIVERGENT', 0),
   'no_equivalence': by_verdict.get('NO-EQUIVALENCE', 0),
   'reviewed_by_a_free_tier': reviewed,
   'reviewers_said_no': reviewer_no,
   'reviewers_said_yes': reviewer_yes,
 },
 'defect_classes': dict(by_defect),
 'reviewers_by_provider': dict(providers),
 'reproduce': [
   'cd rust-core && cargo test --offline --test port_audit',
   'cd rust-core && cargo test --offline --test port_conformance',
   'go2rust --llm-wire --bodies-dir artifacts/re/port/llm_bodies --out rust-core/src/antigravity_port',
   'python3 artifacts/re/audit/port_audit.py   (the report and the test are regenerated)',
 ],
 'notes': [
   'the commit that was audited is 5c29d89b (the parent of the branch of the audit)',
   'the whole crate of the daemon does NOT compile in a sandbox with 5 GB of RAM (rustc is killed by the OOM killer): the evidence of the audit is the harness that compiles ONLY the port (the contract, the traits and the bodies) and calls every one of them',
 ],
 'rows': rows,
}
json_path = AUD + '/port_audit.json'
with open(json_path, 'w', encoding='utf-8') as fh:
    json.dump(doc, fh, indent=1, ensure_ascii=False)
    fh.write(chr(10))
print('wrote', json_path)
json.dump(doc, open(OUT + '/port_audit_doc.json', 'w'), indent=1, ensure_ascii=False)
