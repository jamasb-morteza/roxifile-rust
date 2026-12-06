# Phase 7 acceptance evidence — 2026-12-06

Scope: base commit `3e9da0c3ab120c47e7244e0d0b7303a8c8c02cb6`, plus
test-only acceptance instrumentation. All new runs use the existing
development machine, isolated PostgreSQL, private temporary spool and
loopback Telegram simulator. No real Telegram session or development
database mutation. The simulator exercises real app code and actual TCP
requests, not MTProto.

## Fixed-width A/B: same 4 MiB source

Each test uses the same deterministic payload, 512 KiB part geometry,
25 ms base / 50 ms even-part simulator delay, and fresh test process.
Forwarding wall time excludes ingress staging and final publication/
verification. Order: 1, 4, 4, 1, 1, 4, 2, 8. Every run asserted exact
wire tuples, ledger ranges and attempts, single publication and verified
destination.

| Width | Upload ms (all trials) | Mean ms | Observed peak saves | MiB/s (bytes / mean time) |
|---:|---|---:|---:|---:|
| 1 | 785, 814, 844 | 814.33 | 1 | 4.91 |
| 2 | 620 | 620 | 2 | 6.45 |
| 4 | 452, 479, 485 | 472 | 4 | 8.47 |
| 8 | 380 | 380 | 8 | 10.53 |

Width 4 took 42.04% less forwarding time than width 1 (1.73x goodput).
Width 2/8 have one sample each; this is a controlled local comparison,
not statistical significance or proof of a best production width.

## Memory: separate process per file size

Both staged fixtures use width 8 and 2 ms base delay, the same bounded
part size and source/destination verification. Linux `VmHWM` includes the
test process, framework, allocator and simulator; excludes PostgreSQL and
other processes. The initial reading is taken before staging.

| Bytes | Parts | Initial HWM KiB | Peak RSS KiB | Forward ms | Forward + publication/verification ms |
|---:|---:|---:|---:|---:|---:|
| 4,194,321 | 9 | 58,060 | 73,560 | 420 | 1,269 |
| 52,428,817 | 101 | 58,112 | 74,208 | 4,391 | 12,942 |

For approximately 12.5x file size, peak RSS rose by 648 KiB (0.88%).
This supports bounded-memory behavior in these two isolated runs, not a
hard RSS ceiling, memory-pressure load test or proof for arbitrary sizes,
real MTProto, multiple web/worker processes, or concurrent users.

## HTTP overlap and recovery

The authenticated TUS socket test forwarded 17,301,521 bytes, 34 parts:
first ACK before final PATCH, next committed PATCH while a provider RPC
was outstanding, backlog refusal 429, exact offset after backpressure,
one publication, destination SHA-256 verified. This is the browser's
HTTP contract, exercised by a test client, not live browser MTProto.

Nine independent private-cluster scenarios passed:
overlap; committed worker and database crash; HTTP PATCH process crash;
publication receipt worker crash; client disconnect; application restart;
database outage without HTTP restart; ACK received during database
outage; active upload cancellation. The ACK outage retained the unknown
claim, with one durable ACK and zero replay/publication. A cancelled
upload admitted no further RPC and released quota after cleanup.

## Reserved media playback response under active transfer

The real HTTP server test holds two 16 MiB bulk downloads and two media
sockets. The third playback request is rejected until one client
disconnects. A second pending upload belongs to the requesting playback
owner; after slot release, the test sends five matching 8 KiB PCM Range
requests, each about one second of synthetic WAV data, before and during
a deliberately held admitted provider RPC. Both groups deliver all
40,960 exact bytes while two bulk sockets and the other media socket
remain open. The upload is then completed and independently verified.

| Condition | Request wall times (ms) | Mean (ms) | Maximum (ms) |
|---|---|---:|---:|
| Bulk + media, no admitted upload | 53, 62, 57, 54, 58 | 56.8 | 62 |
| Same sockets + admitted upload RPC | 62, 50, 50, 59, 58 | 55.8 | 62 |

This confirms local HTTP media delivery and capacity isolation while an
upload is in flight, not a sustained network-load simulation or a
measurement of native player's stalls, jitter or perceived sound. The
07D.09 native Chromium playback/telemetry test was validated separately.
No measured improvement of 1 ms is claimed meaningful.

## Reproduce

Run serially on the development machine (Linux, configured isolated test
database, local PostgreSQL tools and private Redis for playback opt-ins):

```bash
cargo test --locked --offline --test telegram_simulator -- local_memory_4_mib --exact --nocapture --test-threads=1
cargo test --locked --offline --test telegram_simulator -- local_large_50_mib --exact --nocapture --test-threads=1
for width in 1 4 4 1 1 4 2 8; do
    cargo test --locked --offline --test telegram_simulator -- "local_width_${width}" --exact --nocapture --test-threads=1 || exit
done
scripts/qa-crash-local.sh --playback-capacity
scripts/qa-crash-local.sh --overlap
scripts/qa-crash-local.sh
for scenario in disconnect application-restart database-outage ack-outage cancelled-upload; do
    scripts/qa-crash-local.sh "--${scenario}" || exit
done
cargo test --locked --offline --test telegram_simulator playback_feedback_ -- --include-ignored --test-threads=1
cargo test --locked --offline --test telegram_simulator local_adaptive_ -- --test-threads=1
cargo test --locked --offline --test durable_upload -- --test-threads=1
cargo test --locked --offline --lib --features grammers-client -- --test-threads=1
cargo fmt --all -- --check
bash -n scripts/qa-crash-local.sh
git diff --check
```

Actual run evidence: PIDs 586844 (six distinct tests, ten executions),
588422 (media capacity + range A/B), 589574 (nine real private-cluster
cases, six playback/adaptive, 17 durable and 111 library tests). All
exited zero. 150 distinct tests, 154 executions, zero failures, two
subprocess fixtures ignored. This is a focused acceptance run, not the
entire repository test matrix.

## Release decision

Local acceptance candidates 07-GATE.01–.06 validated within the scopes
above. 07-GATE.07 remains open: the older 2026-12-04 real ABBA measurement
is documented in [PERFORMANCE-BASELINE.md](PERFORMANCE-BASELINE.md), but
the current build was not retested against live Telegram. Do not equate
the local measured A/B with current-build live evidence. Live tests need
an explicitly approved isolated QA session, migration checks and a
bounded protocol-compatibility matrix. Production multi-host fairness,
memory and playback/network performance budgets, dynamic provider limits,
unknown replay proof and sustained simultaneous native playback with live
uploads remain release gates. No changes to actual environment variables
or application logic; no new migration, commit or push in this step.
