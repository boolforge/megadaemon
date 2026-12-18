#!/usr/bin/env python3
import json, collections
W = '.'
OUT = 'artifacts/re/audit/tool'
Q = chr(34)

src = open(W + '/rust-core/src/antigravity_port/llm_bodies.rs', encoding='utf-8').read()
meta = open(W + '/rust-core/src/antigravity_port/metadata_rpcs.rs', encoding='utf-8').read()
blk = meta[meta.index('BEGIN GENERATED PORT BODIES'):meta.index('END GENERATED PORT BODIES')]

# the bodies: the name of the function and the RPC of the original
bodies = {}
for part in src.split('pub(super) fn llm_body_')[1:]:
    fn = part.split('(')[0].strip()
    idx = src.index('pub(super) fn llm_body_' + fn)
    head = src[:idx]
    doc = head[head.rindex('/// The RPC '):]
    method = doc.split(chr(96))[1]
    bodies[fn] = method

# the delegations: the trait method that calls the body
dele = []
for part in blk.split('super::llm_bodies::llm_body_')[1:]:
    target = part.split('(')[0].strip()
    head = blk[:blk.index('super::llm_bodies::llm_body_' + target)]
    fn = head.rindex('fn ') + 3
    name = head[fn:].split('(')[0].strip()
    dele.append((name, target))

rows = json.load(open(W + '/artifacts/re/oracle/expected.json'))['rows']
ls = {r['method']: r for r in rows if r['service'] == 'exa.language_server_pb.LanguageServerService'}

cases = []
for name, target in dele:
    method = bodies.get(target)
    if method is None:
        cases.append(dict(rpc='UNKNOWN/' + name, method=None, fn=name, target=target, kind='MISSING-BODY', status=None, expected=None, corpus_error=None, corpus_verbatim=None, decoded=None, state_dependent=None, bytes_len=None, sha256=None))
        continue
    r = ls[method]
    if r['kind'] == 'refused':
        exp = dict(type='err', message=r['error_message'])
    elif r['kind'] == 'not-found':
        msg = r['decoded_fields']['message'].split(' (error ID: ')[0]
        exp = dict(type='err', message=msg)
    elif r['kind'] == 'answered':
        df = r.get('decoded_fields')
        if isinstance(df, dict) and list(df.keys()) == ['response']:
            df = df['response']
        exp = dict(type='ok', value=df if df is not None else {})
    else:
        exp = dict(type='panic-original', message=r.get('error_message'))
    cases.append(dict(rpc='exa.language_server_pb.LanguageServerService/' + method, method=method,
                     fn=name, target=target, kind=r['kind'], status=r['status'], expected=exp,
                     corpus_error=r.get('error_message'), corpus_verbatim=r.get('error_message_verbatim'),
                     decoded=r.get('decoded_fields'), state_dependent=r.get('state_dependent'),
                     bytes_len=r.get('bytes_len'), sha256=r.get('sha256')))
json.dump(cases, open(OUT + '/cases.json', 'w'), indent=1)
print('cases:', len(cases), collections.Counter(c['kind'] for c in cases))

L = []
A = L.append
A('use port_audit_harness::antigravity_rpc::LanguageServerService;')
A('use port_audit_harness::antigravity_port::engine::Engine;')
A('use serde_json::json;')
A('')
A('fn main() {')
A('    let engine = Engine::new();')
A('    let mut out: Vec<serde_json::Value> = Vec::new();')
for c in cases:
    if c['kind'] == 'MISSING-BODY':
        continue
    A('    {')
    A('        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {')
    A('            LanguageServerService::' + c['fn'] + '(&engine, Default::default())')
    A('        }));')
    A('        let v = match r {')
    A('            Ok(Ok(response)) => json!({' + Q + 'rpc' + Q + ': ' + Q + c['rpc'] + Q + ', ' + Q + 'kind' + Q + ': ' + Q + 'ok' + Q + ', ' + Q + 'value' + Q + ': serde_json::to_value(&response).unwrap()}),')
    A('            Ok(Err(e)) => json!({' + Q + 'rpc' + Q + ': ' + Q + c['rpc'] + Q + ', ' + Q + 'kind' + Q + ': ' + Q + 'err' + Q + ', ' + Q + 'message' + Q + ': e.message}),')
    A('            Err(_) => json!({' + Q + 'rpc' + Q + ': ' + Q + c['rpc'] + Q + ', ' + Q + 'kind' + Q + ': ' + Q + 'panic' + Q + ', ' + Q + 'message' + Q + ': ' + Q + 'the body PANICKED' + Q + '}),')
    A('        };')
    A('        out.push(v);')
    A('    }')
A('    println!(' + Q + '{}' + Q + ', serde_json::to_string(&out).unwrap());')
A('}')
open(OUT + '/audit_main.rs', 'w').write(chr(10).join(L) + chr(10))
print('wrote audit_main.rs', len(cases), 'cases')