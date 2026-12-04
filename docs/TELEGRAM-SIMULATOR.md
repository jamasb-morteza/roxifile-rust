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

The foreground account worker supports optional --adaptive; --width remains
the upper bound (default 4, maximum 8). Start at min(2, cap), observe only
full successfully acknowledged batches at the current width, establish a
latency baseline, increase by one after three subsequent healthy progress
batches, and halve after two consecutive latency samples exceeding twice the
baseline. Reset the baseline on width change. An isolated spike, partial
batch, idle tick or completed transfer does not trigger growth. A retry or
uncertain result lowers the controller width, but the existing worker stops
and retains the durable retry/review state; it does not silently restart.
Controller history is process-local and not persisted. No speed probing is
required and the default fixed-width behavior remains unchanged.

Existing per-transfer window, lease, immutable generation, durable claim and
ACK rules remain in force. There is no global multi-account resource scheduler,
continuous refill of RPC slots within a batch,
production proxy health integration or music QoS yet. Productive ticks already
skip the 500 ms polling delay. Big-file source verification now avoids
unneeded MD5 while retaining the complete SHA-256 and per-part digest checks.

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
