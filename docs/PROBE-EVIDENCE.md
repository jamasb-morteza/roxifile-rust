# Durable probe runs and observed availability (ROXI-09B)

The proxy registry keeps the existing redacted per-layer evidence and adds a
durable run envelope. Each run has an opaque UUID, proxy ID and owner, route
revision, source (manual or scheduled), mode (basic or extended), database
start/deadline/finish timestamps and measured monotonic duration where known.
No raw URL, password, authorization key, resolved address or response body is
persisted or printed by the evidence commands.

## Admission and recovery

The native Laravel minute scheduler continues to select up to two due opt-in
routes, oldest due first. Manual and scheduled requests share one PostgreSQL
admission gate. A short transaction locks the singleton row, recovers expired
claims, checks the current owner, revision, enabled/scheduled flags and
cooldown, and creates a durable run before any network I/O. There is at most
one admitted running probe per route and two globally for this database.
The cooldown is five minutes from admission; changing the route or configuration
can make it due immediately, but cannot bypass a running claim. A normal
probe has a 60-second outer network deadline and a 90-second durable claim.
The gate is never held across network operations. A claim expires on crash,
and the next scheduler pass or admission reconciles it as interrupted, not
as a connectivity failure. A stalled or suspended process may physically
outlive its lease, but stale results cannot be accepted.

Route replacement, disable and reconfiguration invalidate the prior token.
A stale run becomes superseded without publishing samples. The previous run
still occupies its slot until settlement or expiry. Active runs prevent
proxy deletion. A corrupt encrypted configuration records configuration_error
and retains its cooldown so that the scheduler cannot continually select
the same corrupt route. All layer samples and terminal run state commit
atomically under token/revision fencing. Redis or an external queue is not
required for correctness; PostgreSQL is the source of truth. No distributed
physical-socket count or process-kill recovery test is claimed.

## Availability semantics

The run is reachable only if the basic unauthenticated MTProto response
passes verification. DNS, TCP, SOCKS5 authentication, DC tunnel or MTProto
failure/timeout is unreachable with the first failed prerequisite and its
redacted classification. Interrupted, superseded, configuration errors
and no definitive evidence are unknown. Extended HTTP, DNS and host
observations are independent; they do not override the basic outcome.
The run's basic result is not authenticated Telegram RPC readiness.

Availability is the ratio reachable / (reachable + unreachable) among
retained runs of the current route revision started during the last 24
hours. The denominator excludes unknown and running attempts, which are
reported separately. No samples means unknown, not zero or 100 percent.
This is observed probe success, not elapsed-time uptime or throughput.
The latest measured timestamp, enable/schedule flags and next due time
are shown alongside counts. Stale revision evidence is not silently reused.

A forward-only migration groups existing samples by their original token
as legacy runs. Their source/mode and total duration are not fabricated;
legacy failure details remain in their individual layer samples. Old
workers must be stopped before this migration; preexisting cooldowns are
retained while old tokens are invalidated. Retain the newest 300 terminal
run groups per proxy across revisions, deleting their corresponding layer
samples together; this covers 24 hours at the ordinary five-minute cadence
but frequent reconfiguration can shorten the retained history. Each run
has at most 14 layer samples in extended mode. Retention runs at settlement
and abandoned-claim recovery; active evidence is not pruned. Individual
history and run history display the latest 40 entries each.

## Operator commands

```bash
cargo run --locked --features grammers-client -- proxy:runs USER_ID PROXY_ID
cargo run --locked --features grammers-client -- proxy:availability USER_ID PROXY_ID
cargo run --locked --features grammers-client -- proxy:history USER_ID PROXY_ID
```

All commands are trusted local operator interfaces with owner-scoped
queries. Fixed destination identifiers are derived from the recorded
layer; listener and gateway addresses are not displayed. No automatic
failover or change to forwarding behavior is introduced.

## Validation (2026-12-04)

53 library tests, 5 database tests and 10 proxy-registry integration tests
passed, including 5 new tests for measured availability and owner/revision
isolation, two concurrent local SOCKS5 runs and third-slot refusal, canceled
future recovery/cooldown, corrupt configuration scheduling, and whole-group
retention/window exclusion. Strict Clippy passed with and without Grammers.
The fixture is a local simulator; no external Telegram, HTTPS, DNS or
gateway probes were executed. Existing positive TLS and live diagnostics
gates from ROXI-09A remain open. No scheduler deployment or process-kill,
multi-host concurrency, or complete post-upgrade regression is claimed.
