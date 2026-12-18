#!/usr/bin/env python3
# The human report of the audit.
import json, collections, os, datetime

OUT = 'artifacts/re/audit/tool'
W = '.'
doc = json.load(open(OUT + '/port_audit_doc.json'))
rows = doc['rows']
B = chr(96)
CLASS_TEXT = {
 'answers-where-the-original-refuses': 'the body ANSWERS where the original REFUSES',
 'refuses-where-the-original-answers': 'the body REFUSES where the original ANSWERS',
 'a-different-message': 'the message is NOT the message of the original',
 'different-fields': 'the fields of the answer are NOT the fields of the original',
 'the-original-panics': 'the original PANICS: there is no answer to reproduce',
}
defect_rows = [r for r in rows if r['defect']]
by_class = collections.defaultdict(list)
for r in defect_rows:
    by_class[r['defect']].append(r)

L = []
A = L.append
A('# The audit of the bodies of the parasite')
A('')
A('THE SUBJECT: the ' + str(doc['totals']['bodies_audited']) + ' bodies that the free external LLMs wrote')
A('(' + B + 'rust-core/src/antigravity_port/llm_bodies.rs' + B + ') against the answer that the')
A('ORIGINAL engine gave, captured live (' + B + 'artifacts/re/oracle/expected.json' + B + ').')
A('')
A('THE VERDICT: **' + str(doc['totals']['agree']) + ' of ' + str(doc['totals']['bodies_audited']) + ' reproduce the answer of the original VERBATIM** and')
A(str(doc['totals']['divergent']) + ' do not (one of them cannot: the original panics).')
A('')
A('## The method (independent of the one that wrote the bodies)')
A('')
A('1. The truth is the ORACLE CORPUS: the answer that the original engine')
A('   gave, captured live under qemu-user. The request of the capture is')
A('   EMPTY, so the audit calls every body with an empty request.')
A('2. Every body is CALLED (the port is compiled and the answer of the body')
A('   is compared with the corpus). The comparison of the answered RPCs is')
A('   done ON THE WIRE: the defaults of proto3 are not bytes.')
A('3. The free tiers are the ADVERSARIAL REVIEWERS: each one reads the body')
A('   and the answer of the original and answers YES/NO with the line to')
A('   change.')
A('')
A('## The totals')
A('')
A('| Metric | Value |')
A('|---|---|')
A('| Bodies audited | ' + str(doc['totals']['bodies_audited']) + ' |')
A('| Reproduce the original verbatim | ' + str(doc['totals']['agree']) + ' |')
A('| Do NOT reproduce it | ' + str(doc['totals']['divergent']) + ' |')
A('| No equivalence possible (the original panics) | ' + str(doc['totals']['no_equivalence']) + ' |')
A('| Reviewed by a free tier | ' + str(doc['totals']['reviewed_by_a_free_tier']) + ' |')
A('| The reviewers said NO | ' + str(doc['totals']['reviewers_said_no']) + ' |')
A('| The reviewers said YES | ' + str(doc['totals']['reviewers_said_yes']) + ' |')
A('')
A('## The classes of the defects')
A('')
A('| Class | Bodies | What it is |')
A('|---|---|---|')
for cls, items in sorted(by_class.items(), key=lambda kv: -len(kv[1])):
    A('| ' + cls + ' | ' + str(len(items)) + ' | ' + CLASS_TEXT.get(cls, '') + ' |')
A('')
A('## What the audit found about the BUILD (the port did NOT compile)')
A('')
A('The bodies were not only wrong in their answers: the file of the port did')
A('NOT compile at the commit that was audited (' + doc['audited_commit'][:12] + '). The five errors:')
A('')
A('| Error | Where | Cause |')
A('|---|---|---|')
A('| E0425 | ' + B + 'metadata_rpcs.rs:870' + B + ' | the delegation called a body that was not written |')
A('| E0425 | ' + B + 'llm_bodies.rs:2309' + B + ' | the wire shortened ' + B + 'serde_json::Value' + B + ' to ' + B + 'Value' + B + ' and no import was written |')
A('| E0559 | ' + B + 'llm_bodies.rs:1170' + B + ' | the body built ' + B + 'Ok { ... }' + B + ' without the type of the response |')
A('| E0609 | ' + B + 'llm_bodies.rs:1508' + B + ' | the body read ' + B + 'engine.router' + B + ', a field that the engine does not have |')
A('| E0277 | ' + B + 'llm_bodies.rs:2880' + B + ' | the verb %v became {} and the type of the request does not implement Display |')
A('')
A('THE ROOT CAUSE OF THE FIRST ONE: the scan of the methods that the port')
A('has BY HAND (' + B + 'existing_methods' + B + ') did not see the')
A('methods that are declared ' + B + 'pub(super) fn' + B + ', so the wire')
A('emitted four bodies that duplicated the ones by hand (E0201), and the')
A('file was patched BY HAND to remove them, which left a delegation')
A('without its body (E0425).')
A('')
A('## How to reproduce EVERY verdict')
A('')
A('~~~sh')
for cmd in doc['reproduce']:
    A(cmd)
A('~~~')
A('')
A('The test that the CI runs (' + B + 'rust-core/tests/port_audit.rs' + B + ') has one test')
A('per body: the one that is NOT ignored is the proof that the body')
A('reproduces the answer of the original, and the one that is ignored names')
A('the defect of that body (the diff that fixes it is in the JSON report).')
A('')
A('## The bodies that do NOT reproduce the answer of the original')
A('')
for cls, items in sorted(by_class.items(), key=lambda kv: -len(kv[1])):
    A('### ' + cls + ' (' + str(len(items)) + ')')
    A('')
    for r in items:
        A('- ' + B + r['file'] + ':' + str(r['line']) + B + ' (' + r['body'] + ') — ' + r['method'])
        A('  - the original: ' + json.dumps(r['expected_answer'], ensure_ascii=False)[:220])
        A('  - the port: ' + (json.dumps(r['produced'], ensure_ascii=False)[:220] if r['produced'] is not None else 'n/a'))
        if r['reviewer']:
            A('  - the reviewer (' + str(r['reviewer']['provider']) + '): ' + str(r['reviewer']['verdict']) + (' — ' + r['reviewer']['line'] if r['reviewer']['line'] else ''))
    A('')
A('## The MANIFEST')
A('')
A('The lines of ' + B + 'artifacts/MANIFEST.ndjson' + B + ' for the two artifacts of this audit')
A('are at the end of that file (the format of the repository: one JSON')
A('line per artifact, with its sha256, its producer and its reason).')
A('')
open(W + '/artifacts/re/audit/port_audit.md', 'w', encoding='utf-8').write(chr(10).join(L) + chr(10))
print('wrote the markdown report')
