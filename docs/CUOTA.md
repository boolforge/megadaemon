# The quota of the fleet: how to measure it


> **What this is:** The quota of the fleet: what the number is, how it is measured, the dump of the fleet and what the tool never does.
> **Who should read it:** an engineer who changes the loop, the providers or the harness.
> **Measured vs claimed:** MEASURED: every figure it carries was measured on the device or in the sandbox when it was written. It was not re-measured afterwards.
> **Status:** CURRENT · **Language:** English

The client shows a percentage of the quota, but it does not show the RATE, and
the rate is the only thing that decides what to do: sleep a lane, park the
fleet, or push the release now and pay the price.

## What the number is

It is NOT the context window of a session: the root session of this project
has a limit of 512.000 tokens and used 93.743 of them (18 %) on 2026-12-06,
while the client showed 89 %.  The percentage is the spend of the plan, and
the spend is what the provider anchors (the session tools report it as
`PROVIDER_USAGE_ANCHORED`).

## The method

1. The agent dumps the usage of the sessions (one call per session) into a
   TSV file with four columns:

   ```text
   <title>\t<tokens>\t<unix_seconds>\t<quota_percent_seen>
   ```

   The fourth column is the percentage that the client showed at that moment.

2. The native tool reads the dump and answers the three questions that
   matter:

   ```bash
   cargo run --release -p megadaemon-herramientas --bin md-cuota -- \
     state/cuota-flotilla.tsv 3600
   ```

   * the tokens per hour (the burn of the last window),
   * the share of every lane (who is burning it),
   * the ETA to 100 %, when there are two dumps with the percent column.

3. The decision rule, measured on 2026-12-06 (81 % -> 89 % in about 90
   minutes with nine lanes running):

   * more than 8 % per hour => PARK the fleet: no new lanes, only the
     integration of what is already done,
   * 3 % to 8 % => sleep the lanes that are far from delivering, keep the
     ones that are finishing,
   * below 3 % => the translation and the nativization can run in parallel.

## The dump of the fleet

The file lives in `state/cuota-flotilla.tsv` (the state folder of the
project).  It is written by the agent, because only the agent can read the
session tools.  The scheduled review (every 3 h 15 min) refreshes it, so the
numbers are never older than the review itself.

## What this tool NEVER does

It never prints a credential, a token or a key: only the title of the lane,
its share of the burn and the rate.
