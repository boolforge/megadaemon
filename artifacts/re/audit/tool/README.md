THE TOOL OF THE AUDIT

~~~sh
# 1. the generator writes the bodies (the same command that the CI runs)
go2rust --llm-wire --bodies-dir artifacts/re/port/llm_bodies --out rust-core/src/antigravity_port

# 2. the cases: one per body of the parasite (the corpus is the truth)
python3 artifacts/re/audit/tool/gen_audit.py

# 3. the harness: it compiles the port ALONE and calls every body
cd artifacts/re/audit/tool/harness && cargo run --offline --quiet > ../actual.json

# 4. the verdict (byte-accurate: the bytes of the corpus say which fields
#    are ON THE WIRE) and the report
cd ../../.. && python3 artifacts/re/audit/tool/verdict.py
python3 artifacts/re/audit/tool/report_rows.py
python3 artifacts/re/audit/tool/gen_artifacts.py
python3 artifacts/re/audit/tool/gen_md.py
python3 artifacts/re/audit/tool/gen_test.py
~~~

The CI runs the proof of every verdict as a test:
`rust-core/tests/port_audit.rs` (one test per body: the one that is NOT
ignored is the proof that the body reproduces the answer of the original
VERBATIM).
