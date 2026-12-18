# The audit of the bodies of the parasite

THE SUBJECT: the bodies that the free external LLMs wrote for the port of
the ORIGINAL engine (`rust-core/src/antigravity_port/llm_bodies.rs`),
measured against the answer that the original engine gave, captured live
(`artifacts/re/oracle/expected.json`).

THE FILES

* `port_audit.json` — the machine-readable report: one row per body with
  the RPC, the verdict, the answer that the original gave, what the body
  produces, the evidence (the file and the line), the verdict of the
  free-tier reviewer and the diff that fixes it.
* `port_audit.md` — the same, for a human: the totals, the classes of the
  defects and the bodies that do NOT reproduce the answer of the original.

THE TEST

`rust-core/tests/port_audit.rs` is the test of the audit: one test per
body of the parasite. The test that is NOT ignored is the proof that the
body reproduces the answer of the original VERBATIM; the one that is
ignored names the defect of that body (the report has the diff).

~~~sh
cd rust-core && cargo test --offline --test port_audit
cd rust-core && cargo test --offline --test port_conformance
~~~

THE METHOD (independent of the one that wrote the bodies)

1. The truth is the oracle corpus: the live answer of the original.
2. Every body is CALLED with an empty request (the request of the
   capture) and its answer is compared with the corpus. The comparison of
   the answered RPCs is done on the wire: the defaults of proto3 are not
   bytes.
3. The free tiers are the adversarial reviewers: each one reads the body
   and the answer of the original and answers YES/NO with the line to
   change.
