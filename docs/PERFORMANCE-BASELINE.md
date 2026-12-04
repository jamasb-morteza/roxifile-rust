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
