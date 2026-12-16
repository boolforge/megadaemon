# The test suite of `agy-next`

**What this is:** the suite of the clean-room crate, and the bugs that it
found.  It is not a list of examples: it is a matrix of properties, a
conformance of the protocol and a set of tests that touch the real system.

**Status (MEASURED 2026-12-16):** **69 tests** (the crate had **six**), of
which **16,800 generated cases** (the properties), and **eleven real bugs**
found and fixed.  The whole suite runs in **less than a second** and the
crate has **zero external dependencies**.

## THE GAP THAT WAS THERE

`agy-next/.github/workflows/ci.yml` existed, but GitHub only reads the
workflows of the ROOT of the repository: **not one test of the crate was ever
executed by the CI**.  The six tests it had were dead weight with a runner
that never ran.  Now the job `agy-next` of `.github/workflows/build.yml`
builds the workspace, runs every test and lints it (the warnings are errors).

## The matrix

| crate | what it proves | tests |
|---|---|---|
| `agy-core` | the properties of the escaping and of the JSON reader, and the system: the shell, the audit, the watcher, the package store, the task store and the PTY | 34 |
| `agy-mcp` | the conformance of the JSON-RPC 2.0: the ids, the notifications, the parse errors, the unknown tools, the sandbox and the confirmation | 16 |
| `agy-agent` | the payload of the two providers, the endpoint (the key is a header), the detection of the call of a tool | 10 |
| `agy-cli` | the binary as a user runs it: the telemetry, the audit, the exec, the PTY, the MCP through the pipe, the task store | 9 |
| `agy-testkit` | the harness of the properties: the PRNG, the generators, the shrinker and the strict JSON reader (it is a workspace member, not an external crate) | the library |
| **total** | | **69** |

## The property harness (`agy-testkit`)

Zero external dependencies is a DESIGN of this workspace (it has to build on
Android/ARM64 with nothing but `std`), and a suite of hand-written examples
does not find what a generator finds.  The harness is therefore written here:

* a **seeded PRNG** (xorshift64*): the same seed always gives the same cases,
  so a failure is reproducible (`Rng::new(SEED_BASE + i)`);
* the **generators**: the strings with the quotes, the backslashes, the control
  characters, the unicode and the emoji; the random bytes; the JSON lines
  whose values are of every kind and whose keys are in a random order;
* the **runner**: it catches the panics of the property and it reports the
  seed of the first failure;
* the **counters**: the number of cases that the suite ran is measured and
  printed (the CI shows it).

The **judge is independent**: the answers of the server are validated with a
strict JSON reader written in the harness, NOT with the parser of the
workspace (a parser that is wrong cannot certify itself).

## The bugs that the suite found (all fixed)

| # | the bug | the test that found it |
|---|---|---|
| 1 | the JSON reader matched a key that was inside another value (`{"x":"id","id":5}` read the value) | `a_key_inside_a_value_is_not_a_key` |
| 2 | the JSON reader PANICKED with a multi-byte character (a byte of an emoji read as a Latin-1 space) | `the_json_reader_returns_a_piece_of_the_input` |
| 3 | the task store accepted a TAB or a NEWLINE and CORRUPTED the TSV | `the_task_store_rejects_the_control_characters` |
| 4 | the MCP wrote a STRING id without its quotes: the answer was not JSON at all | `the_id_comes_back_the_way_it_came` |
| 5 | the MCP answered the NOTIFICATIONS (the protocol says that they get no answer) | `a_notification_gets_no_answer` |
| 6 | the MCP answered a malformed line with "method not found" instead of a parse error | `a_line_that_is_not_json_is_a_parse_error` |
| 7 | the MCP answered an unknown tool with a text blob instead of an error of the protocol | `a_tool_that_does_not_exist_is_the_invalid_params` |
| 8 | the MCP read ANY file of the machine (the shadow of the phone included) | `the_tools_that_touch_the_machine_respect_the_policy` |
| 9 | the MCP ran ANY command without a confirmation | `the_tools_that_touch_the_machine_respect_the_policy` |
| 10 | the agent put the API key IN THE URL (the URL is visible in the list of the processes) | `the_endpoint_does_not_carry_the_key` |
| 11 | the agent did not detect the call of a tool when the model wrapped it in a fence | `the_call_of_a_tool_is_detected_inside_a_fence` |

## The rules that the suite keeps

* The **escaping is reversible** (the harness decodes it with its own reader).
* The **reader never panics**, whatever the bytes are (the fuzz: 3,000 random
  byte strings).
* The **reader reads the top level**, whatever the order of the keys is.
* The **shell** returns the exit code, separates the stdout and the stderr and
  runs where it is told to.
* The **audit** counts the files, the bytes and the extensions, ignores the
  noise of the build and finds the capabilities.
* The **watcher** fires when the file changes and never for a file that does
  not exist.
* The **stores** refuse the control characters and survive the corruption.
* The **PTY** returns the exit code, survives a lot of output and never panics.
* The **protocol** answers the ids as they came, ignores the notifications,
  distinguishes the parse errors and the invalid requests, and refuses the
  tools that touch the machine without the sandbox and the confirmation.
* The **payloads** of the agent are always valid JSON, whatever the prompt is.

## How to run it

```bash
cd agy-next
cargo test --offline --workspace     # the whole suite
cargo clippy --offline --workspace --all-targets -- -D warnings
```

The CI runs both, and the job `agy-next` publishes the number of tests that
ran in the log of the run.
