# Live performance baseline — 2026-12-04

Initial bounded development-machine measurement, not a release benchmark. Same Rust account, DC4, proxy, payload, debug binary and 512 KiB part size. One warm runtime, ABBA widths 1/4/4/1, 2 MiB per trial. Source and remote files retained. No 200 MiB test; no Finland workload. Existing PHP source remains unchanged.

## Rust staged trials

| Trial | Width | Transfer | Upload s | MiB/s | Source check s | Publication RPC s | Download/hash s | Total s |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | 1 | 2 | 10.515 | 0.190 | 0.238 | 0.248 | 3.381 | 14.675 |
| 2 | 4 | 3 | 7.303 | 0.274 | 0.413 | 0.195 | 1.822 | 10.033 |
| 3 | 4 | 4 | 5.796 | 0.345 | 0.233 | 0.219 | 1.292 | 7.765 |
| 4 | 1 | 5 | 6.996 | 0.286 | 0.240 | 0.170 | 3.051 | 10.718 |

Mean upload time: width 1 8.756s, width 4 6.549s. Aggregate throughput improvement 33.7%; upload time reduction 25.2%. Two repeats per width; network variation and order effects remain. Width 2/8, larger files, optimized release binaries and statistical confidence intervals are pending.

Process-level resource sample for the entire four-trial debug run including restore and shutdown: elapsed 44.770 s, user CPU 7.880 s, system CPU 0.132 s, peak RSS 119204 KiB. No daemon/database/system memory included. Do not compare this directly with PHP caller RSS.

## Live internal ingress overlap

Transfer 6, 2 MiB, width 4, final message [redacted]. First part RPC began at 2026-12-03T22:47:01.327948Z; full ingress committed at 2026-12-03T22:47:01.555789Z while confirmed=0; first part RPC returned successfully at 2026-12-03T22:47:02.981610Z. Full ingress committed 0.228s after the RPC began and 1.426s before it returned. Remaining three part RPCs were then concurrently in flight. All four ACKs and the full remote SHA-256 verified. Total 7.191 s, upload wall time 4.754 s (includes overlap), publication/verification 2.372 s. This proves overlap of the real durable internal ingress service and MTProto RPC, not actual browser/network HTTP PATCH traffic.

## Legacy diagnostic (separate isolated PHP QA account)

Guarded legacy test suite ran from a temporary source copy, with explicit paired DC4 preflight; no production PHP session was changed. 2 MiB encrypted fixture, distinct SHA-256/account, network conditions and timing boundaries, so not an apples-to-apples language comparison.

| PHP measure | Seconds | MiB/s |
|---|---:|---:|
| MadelineProto legacy | 6.985 | 0.286 |
| PHP TUS width 4 | 4.995 | 0.400 |

PHP download/verify 0.707s, hash/decryption/cleanup passed; exit 0. Caller RSS 120356864 bytes; daemon RSS not sampled. Proxy equality between the two account sessions has not been independently established. Do not infer a Rust speedup or slowdown from these figures.

## Reproduce

```bash
cargo build --locked --offline --features grammers-client
RUST_LOG=off,roxifile_bench=info LOG_FORMAT=json target/debug/roxifile-rust telegram:roxi-bench 1 1 --confirm
RUST_LOG=off,roxifile_bench=info LOG_FORMAT=json target/debug/roxifile-rust telegram:roxi-bench 1 1 --confirm --overlap
```

Both commands publish new synthetic files only with explicit confirmation; require a local QA owner and an already-authorized exclusive personal session. They refuse prior unfinished work. Each invocation is bounded (four staged trials or one overlap trial), not an unattended production load test.

## Evidence paths

- `storage/logs/roxifile-rust-bench-20261203T224334Z.log`
- `storage/logs/roxifile-rust-overlap-20261203T224659Z.log`
- `storage/logs/roxifile-legacy-bench-20261203-dc4.json` (sanitized structured PHP records)

All five Rust benchmark transfers independently confirmed completed, 2097152 verified bytes, identical source digests and 20 acknowledged parts. Remaining gates: matched identity/payload/encryption/proxy/timing, repeated alternating PHP/Rust trials, larger file/width matrix, full browser HTTP TUS test, optimized build, production resource and fault/load tests.

## ROXI-11B.11 — Controlled monitoring and music benchmarks (2026-12-06)

See ROADMAP ROXI-11B.11 for individual wall times and live QA evidence. All 9 benchmark executions passed: 6 fixed-width 8 MiB monitoring AB trials (ON 5.008 vs OFF 4.524 MiB/s aggregate; no observed latency increase, noisy small sample), 3 actual Redis pressure trials (idle 3.045, active 3.129, at-risk 2.203 MiB/s; at-risk observed 27.67% lower aggregate goodput and width 1 versus idle 2). Controlled loopback only; do not infer causal speedup, real music QoE or exact overhead for arbitrary workloads. Additional controlled AB acceptance: /tmp/roxifile-11b11-download-overhead.log, six successful executions, each with a fresh 8 MiB upload, verified publication, retirement of only the simulator fixture, four cache-read batches at width 4, full-cache SHA-256 verification, and presence/absence of actual observations as configured. Upload repeat: ON 1264.321/1200.463/1329.547 ms (mean 1264.777, aggregate 6.325 MiB/s); OFF 1217.636/1086.051/1280.730 ms (mean 1194.806, aggregate 6.696 MiB/s); observed elapsed change +5.86%. Download cache: ON 2304.797/2440.771/2099.695 ms (mean 2281.754, aggregate 3.506 MiB/s); OFF 2313.196/2682.717/2407.606 ms (mean 2467.840, aggregate 3.242 MiB/s); observed elapsed change -7.54%. Small sample, no general overhead bound or causal speedup; both engines now measured. Real DC4 transfer 7 had four RPC timeouts and 0 ACK bytes; no successful live throughput measured.

2026-12-13 (Telegram Focus Track Step 5 — Local Simulator Stress & Telemetry Harness, zero external network): `scripts/qa-telegram-stress-local.sh` ran `tests/telegram_feasibility_stress.rs` (**4/4** in default and **4/4** in `--features grammers-client`) plus `scripts/qa-telegram-local.sh --large` (`local_large_50_mib` **1/1**). Measured telemetry (debug builds, local simulator + PostgreSQL):
- Simultaneous 8 MiB multipart upload (2 ms synthetic part delay, width 4) + concurrent `Playback` (`/preview`) and `Interactive` (`/download`) HTTP Range `206` streams:
  - Default build: `elapsed_ms=8627.57`, `throughput_mib_s=0.93`, `proc_vm_hwm_kib=93388` (~91.2 MiB peak RSS).
  - `--features grammers-client` build: `elapsed_ms=9959.33`, `throughput_mib_s=0.80`, `proc_vm_hwm_kib=99432` (~97.1 MiB peak RSS).
- 50 MiB (`52,428,817` bytes, `101` parts, width `8`) local simulator replay (`local_large_50_mib`): `upload_ms=12909`, `total_ms=41089`, `peak=8`, `verified=true`, `initial_hwm_kib=68844`, `peak_rss_kib=84812` (~82.8 MiB peak RSS).
- Multi-account concurrent uploads/downloads, proxy switching (`PATCH /account/telegram-connections/{id}/proxy`) + `Fault::TemporaryOnce`, and worker `Fault::FloodOnce` fence takeover (`worker-alpha -> worker-beta`, `fence` strictly increased) all verified locally with exact SHA-256 checks. These measurements cover controlled local simulator/PostgreSQL runs only; live MTProto network QA (`ROXI-03H`/`ROXI-24D`) and paired PHP-vs-Rust same-hardware benchmarks (`ROXI-25A/B/D`) remain open (**Release: Not ready**).

2026-12-13 (Live Telegram DC4 Bounded QA via `telegram:roxi-discovery-qa 1 1 --confirm --roundtrip`, `--features grammers-client`, operator-authorized session `1`):
- Route `socks5://127.0.0.1:10808`: `restore_ms=1730`, `dialogs(10)=3819ms`, `saved_messages(10)=684ms`, `refresh_document_reference(38779)=1001ms`, `GetFile(4096)=229ms`.
- Route `http://127.0.0.1:10808` (live `HttpConnectBridge`): standalone discovery (`restore_ms=1362`, `dialogs=4495ms`, `saved_messages=862ms`, `refresh=317ms`, `GetFile(4096)=181ms`); full `1,048,593` B roundtrip (`transfer_id=8`, `message_id=38829`, `DC 4`): `part=0` `11.36s` (early forwarding ACK), `part=1/2` `16.76s`/`16.73s`, source verify `0.176s`, publish `0.211s`, full `GetFile` SHA-256 verification `5.605s`, total `35.56s`, post-publish `refresh_ref=368ms`, `GetFile(4096)=159ms`. Paired PHP-vs-Rust live same-hardware/same-network benchmarks (`200 MiB+`) remain open.

2026-12-14 (Optimized Release-Binary 200 MiB Local Loopback Transfer Benchmark via `bash scripts/qa-bench-200m.sh` driving `target/release/roxifile-mesh-agent` over TLS 1.3 Ed25519 LAN v2):
- Verified bytes: `209,715,200` B (`200 MiB`, SHA-256 `bf375859eeb4cfaf4e51cc8554d5d14a03f9eb4f6419e7b966becf2d60cbbec9`).
- Wall time & throughput: `48.406s`, `4.13 MiB/s` aggregate across two release agent processes on local loopback (`0` control-plane file payload bytes, `111,014` control-plane JSON bytes, `max_child_rss_kib=438492` in harness).
- Scope note: Controlled local loopback release measurement only; cross-host WAN and live >200 MiB Telegram MTProto benchmarks remain open (**Release: Not ready**).
