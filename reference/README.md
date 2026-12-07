# `reference/`: the material the Rust code has to keep satisfying

MEASURED 2026-12-01 (`integracion/nativa-v2` @ `bc08583`).  The inventory is
not a guess: `md-gates estado reference` walks the tree and prints it.

# #0) What this directory IS

It is **not** a copy of somebody else's code and **not** dead weight: it is
the *conformance material*.  Two things live here:

1. **The SEERE engine of the analyst, v10 and v11** (`reference/python/`).
   The v11 engine was a rewrite of v10; the Rust implementation
   (`rust-core/src/seere_v11.rs`) has to behave like v11, and
   `regression_v11.json` is the set of cases that prove it.  Keeping the
   Python here is what makes the migration auditable: the boss can run the
   old engine and the new one side by side.
2. **The `lsauth` contract** (`reference/go/lsauth/` + `reference/ls_auth_contract.json`).
   The Go package is the upstream implementation of the login/auth flow and
   the JSON is the CONTRACT that the Rust code (`rust-core/src/ls_auth/`)
   has to satisfy.  `tools/ls_auth_contract_check.py` compares them.

# #1) The map of the tree (17 files, 219 KB)

| file | lines | class | what it is |
|---|---|---|---|
| `python/seere_v11.py` | 1.704 | reference | the v11 engine (the one the Rust has to match) |
| `python/seere_v10_original.py` | 827 | reference | the v10 engine (the one it replaced) |
| `python/test_seere_v11.py` | 436 | reference | the tests of v11 |
| `python/gbnf_check.py` | 418 | reference | the checker of the grammar |
| `python/regression_v11.json` | 240 | fixture | the cases of the regression |
| `python/README.md` | 46 | document | how to run them |
| `ls_auth_contract.json` | 170 | contract | the contract of the login/auth flow |
| `go/lsauth/authresult.go` | 264 | reference | the upstream Go implementation |
| `go/lsauth/decision.go` | 270 | reference | idem |
| `go/lsauth/failure.go` | 240 | reference | idem |
| `go/lsauth/terminal.go` | 208 | reference | idem |
| `go/lsauth/endpoint.go` | 181 | reference | idem |
| `go/lsauth/doc.go` | 100 | reference | the documentation of the package |
| `go/lsauth/*_test.go` (3) | 332 | reference | the tests of the Go package |
| `go/lsauth/go.mod` | 3 | asset | the module |

# #2) Who uses it

| consumer | what it does with it |
|---|---|
| `rust-core/src/ls_auth/model.rs` | the Rust model is checked against the contract |
| `tools/ls_auth_contract_check.py` | compares the Rust implementation with `ls_auth_contract.json` |
| `tools/audit_v10.py` | audits the migration from the v10 engine |
| `tools/backup.py` | reads the reference material of the backup formats |

# #3) The rules (what has to be true)

1. **The contract is the truth, not the implementation.**  When the Go
   package and the contract disagree, the CONTRACT wins and the Go package
   is what has to be updated (or the contract, with a new version).
2. **A change of the contract is a version change.**  The JSON has to say
   what version it is (today it does not: the gate says so), so that a
   reader knows whether it understands it.
3. **The regression fixtures are the proof.**  A change in
   `rust-core/src/seere_v11.rs` that is not covered by
   `regression_v11.json` is not covered at all.
4. **The Python here is IRREDUCIBLE** (ceiling `reference|3385`): it is the
   material of the analyst's PC, it does not run on the phone, and it is
   exactly what makes the Rust port auditable.  It is not a candidate for
   the nativization ratchet: rewriting it would destroy the reference.

# #4) The commands

```bash
# the inventory of the tree
cargo run --release --manifest-path crates/gates/Cargo.toml -- estado reference

# the conformance check of the contract (the one the CI runs)
python3 tools/ls_auth_contract_check.py
```

# #5) What must NOT happen here

* a *copy* of the Rust implementation (that is the opposite of a reference:
  it would rot in two places);
* credentials (the contract has no secrets);
* a new language that nobody reads: the two languages that are here (Python
  and Go) are the ones of the UPSTREAM material.
