# Local Telegram RPC simulator

## Purpose

Use the local simulator for routine transfer correctness, controlled fault
injection, concurrency experiments and regression measurements. Reserve live
Telegram for short compatibility smoke tests. Network variability is not a
reason to spend excessive time comparing throughput on real proxies.

Run on the development machine:

```bash
./scripts/qa-telegram-local.sh
```

The test harness binds an ephemeral port on 127.0.0.1, starts a test-only TCP
server, and tears it down with the test. No production service, new container,
credential, Telegram login, external connection, DNS lookup or actual remote
message is required. Existing isolated PostgreSQL test configuration is
required; the test uses real durable transfer rows and a private temporary
spool. No synthetic session is added to the development database.

## What is simulated

```text
Durable ingress -> Spool -> PostgreSQL part ledger -> PartTransport
    -> loopback TCP framed RPC -> simulated temporary parts / published document
    -> PublicationTransport -> remote bytes -> SHA-256 -> fenced completion
```

The simulator is under tests/support/telegram_simulator.rs; it cannot be
selected as a production provider. The wire format is a bounded JSON metadata
frame and binary body, not MTProto/TL. One connection per simulated RPC is
intentional; it does not reproduce Grammers' connection reuse, crypto,
Telegram routing, server-side bandwidth, TCP congestion, mobile/client
authentication, account limits or exact Telegram error semantics. It stores a
single at-most-64 MiB synthetic file in an unlinked temporary file on disk and
accepts at most eight concurrent handlers. Part-presence metadata is bounded
by the maximum file size. The server uses bounded 512 KiB payload buffers;
its temporary storage is intentionally not crash-durable. Neither client nor
server allocates an unbounded frame.

Each save call has deterministic per-part latency (even index: 2x; odd: 1x).
Publication validates file identity, complete part geometry and small-file
MD5. The big-file contract skips MD5 and requires the big-file flag. Download
returns the actual previously uploaded bytes rather than fabricated matching
data. Fault profiles cover one flood wait, lost ACK after part acceptance,
lost publication response after acceptance, corrupt downloaded bytes,
a definite temporary provider error, and expired parts at publication. The real application state machine must handle
these failures without claiming completion or silently deleting source data.

The simulator does not prove actual Grammers InputFileBig serialization or
Telegram retention semantics. The 11 MiB + 17 B fixture exercises the
application's big-file contract; an actual large-file MTProto smoke test is
still outstanding. Expired parts currently require review rather than automatic
generation replacement.

## Baseline

2026-12-04: serial debug test run, 4 MiB identical fixture, eight 512 KiB parts,
25 ms base / 50 ms even-part latency. Upload wall time includes local
PostgreSQL, spool reads/digest/ledger updates and loopback RPC:

| Width | Upload ms | Peak simultaneous simulated saves |
|---:|---:|---:|
| 1 | 671 | 1 |
| 2 | 529 | 2 |
| 4 | 392 | 4 |
| 8 | 346 | 8 |

A separate 11 MiB + 17 B test used width 4, 23 parts, 1,134 ms upload.
Every successful transfer was published and independently download-verified.
These are one-run diagnostic timings, not throughput guarantees. A fixed
per-request delay is not a shared-bandwidth link model; the benchmarks are
useful for comparing this application under the same test profile, not for
selecting the optimal width for all networks.

## Adaptive mode

Both the foreground account worker and supervisor support optional `--adaptive`.
The configured `--width` remains the upper bound (default 4, maximum 8); fixed
mode is unchanged and `--width 1` is the sequential fallback.

The controller measures exact durably acknowledged bytes per forwarding tick
wall time, not the contiguous cursor delta, and observes maximum part latency.
Full healthy progress batches establish an EWMA baseline, then probe +1 after
three further healthy batches. A higher width must improve goodput by at least
5% or it is reverted with a cooldown. Two sustained latency (>2x baseline) or
goodput (<50% baseline) drops halve width. Final tails, idle and partial batches
do not promote growth. Repeated permit contention reduces the target. FloodWait,
proxy failures, review and cancellation fall to sequential; retryable failure
density controls the other reductions. The worker still honors durable retry
deadlines, stops on retry/review, and does not silently restart remote work.

An owner-scoped advisory snapshot bounds requested width by persisted transfer
geometry, committed backlog, global/account/connection/DC configured caps,
competing ready upload (two parts), and recent current-revision assigned proxy
observations. The latest relevant observations from at most 32 samples within
five minutes can conservatively reduce width; DC2 and MTProto observations
apply only to DC2. Actual forwarding rechecks all durable and kernel permit
gates. Proxy change resets the profile; fresh retry history starts at one.

`ROXIFILE_ADAPTIVE_MEMORY_FLOOR_MIB=256` sets advisory memory headroom.
Linux MemAvailable and readable cgroup v2 ancestor limits bound it; a two MiB
per-part headroom heuristic limits requested width, unknown or low memory
falls back to one. This is not a hard memory reservation or an RSS guarantee.
No active external speed probe is required. Controller history is process-local
and reset on transfer/generation or route changes, not a persisted learned
optimum. Playback feedback is experimental and default off. Set
`ROXIFILE_MUSIC_AWARE_ADAPTIVE=true` consistently in the HTTP and worker
environment and use `--adaptive` to enable it. Verified native audio preview
reports bounded buffered time and wait duration while playing, with four-second
heartbeats and at most one report per two seconds. Authenticated owner-scoped
Redis cache hints expire after 15 seconds (at most two keys per owner, no track
history). Healthy playback caps requested width at two; less than 1.5 seconds
of playable buffer or a wait of 250 ms or longer caps it at one. No learning
upward during playback; resume conservatively after hints expire. Read failures
time out within 250 ms and use ordinary adaptive behavior. Fixed mode and
durable admission are unchanged. Existing HTTP Range QoS is separate.
The feature currently applies to verified audio preview, not the future
dedicated music player, and is not a guaranteed stall-prevention mechanism.

2026-12-06: playback policy and authorized HTTP/Redis integration, actual
Chromium native WAV playback with synthetic server, and simulator batch
width 2/1/expiry and outage recovery validated; 169 backend tests, 40 frontend
tests and one browser suite passed. Live simultaneous upload/playback A/B and
real production latency measurements remain required.

2026-12-06: eleven deterministic policy tests, three adaptive simulator tests
and selected broader regressions (196 distinct passing) validated the local
candidate. No real Telegram or production performance claims.

## Simulator-first regression policy — 2026-12-04

Routine correctness, regression, fault injection, resource experiments and
throughput tuning use the offline local harness. Live Telegram is reserved for
explicit, bounded protocol compatibility checks; do not infer language or
transport superiority from unstable internet conditions. No 200 MiB fixture.
The legacy repository remains read-only. No change to active Telegram sessions.

```bash
./scripts/qa-telegram-local.sh --quick   # skip the 50 MiB fixture and ignored crash harnesses
./scripts/qa-telegram-local.sh --full    # regular integration suite (default)
./scripts/qa-telegram-local.sh --large   # only 50 MiB + 17 bytes
```

All commands use --locked --offline and serial Rust tests. The test
database, ephemeral ports and temporary source/destination files are
isolated from the actual application. These are integration tests, not
a standalone fake MTProto service.

### Shared link profile

A configurable positive byte rate and deterministic per-request latency
model a single serialized byte-service budget across simulated upload and
download handlers. The rate delay occurs before save acceptance or read
response, not in the real socket send path. It counts payload bytes only,
not packet/frame overhead. This is a deterministic application-level
service model, not kernel traffic shaping, packet loss or independent
full-duplex TCP. A 2 MiB upload at 8 MiB/s cannot finish its modeled
payload service in less than 250 ms, regardless of parallel width.

Observed 416 ms upload in the width-4 test at this rate; both directions
accounted for exactly 4,194,304 bytes. Full publication and SHA-256
verification passed. Lower-bound and exact byte-accounting assertions,
not exact wall-clock timings, define correctness.

### Expanded regression results

Serial default-feature debug suite: 16/16 passed, 34.96 s test execution.
The 50 MiB + 17 B staged fixture produced 101 ACKs at maximum width 8,
4.114 s forwarding and 12.721 s forwarding plus publication/verification
(excludes staging of the source). One temporary file per simulator
contains the actual uploaded bytes; the client reads them back in chunks.
The fixture stages the source before forwarding; it is not a browser TUS
or sustained backlog test.

| Fixture | Width | Local forwarding |
|---|---:|---:|
| 4 MiB | 1 | 710 ms |
| 4 MiB | 2 | 517 ms |
| 4 MiB | 4 | 399 ms |
| 4 MiB | 8 | 349 ms |
| 11 MiB + 17 B | 4 | 1,124 ms |
| 50 MiB + 17 B | 8 | 4,114 ms |

Measurements are diagnostics, not fixed performance assertions. No live
Telegram transfer was performed.

### Recovery coverage

- Definite temporary failure persists retry class/count and future
  retry deadline. Early acquisition fails. After the test advances the
  persisted deadline, a sequential retry transmits only the missing part.
- Partial slow ingress never dispatches an incomplete source part;
  each complete part is forwarded and the final short tail is verified.
- A supervised pre-publication generation reset after abandoning the
  old simulated endpoint preserves ingress and retained source bytes,
  resets the confirmed cursor, fences the old lease, preserves prior
  digest evidence, and forwards into a new temporary provider identifier.
  The new generation is published and fully download-verified.
- The production restart_generation mutation now explicitly requires
  a retained spool and no publication intent. The simulator test does
  not implement automatic production recovery or prove that a live
  remote request is drained. Actual process/host crash, expired
  bound-lease takeover, automatic part expiration recovery after
  publication intent and production reconciliation remain open.


## Actual process and database interruption

Run ./scripts/qa-crash-local.sh for a separate, disposable PostgreSQL cluster and independent application processes. This suite is explicitly ignored in ordinary cargo test runs to prevent touching shared services. The worker SIGKILL and immediate PostgreSQL restart completed successfully with the loopback simulator; see CRASH-RECOVERY.md. Regular simulator tests also cover expired-lease classification and a real physical ingress crash subprocess.
