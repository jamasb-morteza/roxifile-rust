# Managed proxy registry and diagnostics (ROXI-09A)

This is a local operator-only SOCKS5 registry, not a public HTTP API or
a general-purpose network scanner. Credentials are read from the existing
private route-file contract (absolute path, parent 0700, regular file
0600, owner only, no symlinks or multiple links). They are encrypted by
Laravel crypt in PostgreSQL, bound to user ID, proxy ID and revision.
Keep the application encryption key private. The stored route is never
printed by list/history. Operator-supplied names should not contain secrets.

## Operator usage

```bash
cargo run --locked --features grammers-client -- proxy:create USER_ID NAME /absolute/private/route
cargo run --locked --features grammers-client -- proxy:list USER_ID
cargo run --locked --features grammers-client -- proxy:assign USER_ID SESSION_ID PROXY_ID
cargo run --locked --features grammers-client -- proxy:configure USER_ID PROXY_ID --enabled --scheduled
cargo run --locked --features grammers-client -- proxy:probe USER_ID PROXY_ID
cargo run --locked --features grammers-client -- proxy:history USER_ID PROXY_ID
cargo run --locked --features grammers-client -- proxy:update USER_ID PROXY_ID NAME /absolute/private/route
```

Omit the optional proxy ID from proxy:assign to clear an assignment;
proxy:delete removes only an unassigned proxy, including its history.
The configure command sets both boolean flags (omitted means false).
Scheduled probing is opt-in; creating a proxy does not initiate network
traffic. Foreign owner assignments are prevented both in queries and by
a composite PostgreSQL foreign key. All commands require trusted local
operator access; do not expose them to untrusted request inputs.

```bash
cargo run --locked --features grammers-client -- \
  telegram:forward USER_ID SESSION_ID API_ID --assigned-proxy --download --publish
```

Assigned-proxy mode is explicit and mutually exclusive with --direct
and --proxy-file. It uses the same safe dispatch-boundary reconnect
protocol as ROXI-08B. Missing, disabled, invalid or inaccessible assignments
stop the worker; no direct fallback. Other session commands continue to
use their existing operator-selected route. Assignment lookup and route
read are one database statement; there is still a normal cooperative
batch boundary before a change takes effect. No automatic health-based
failover is implemented. Existing private-file and prompted modes remain.

## Independent diagnostic layers

* DNS: local proxy hostname resolution; skipped for numeric IPs.
* TCP: connect to the configured SOCKS5 listener.
* SOCKS5: negotiate no-auth or username/password authentication.
* DC2: fixed Telegram DC2 SOCKS CONNECT target; a successful reply only
  indicates that the proxy reported a successful tunnel.
* MTProto: bounded unauthenticated req_pq_multi / resPQ exchange with
  unpredictable nonce, exact frame-length and vector validation. It does
  not authenticate a Telegram account or establish a trusted auth key.

Each stage has a five-second timeout; later dependent stages are skipped
on failure. The route is resolved locally, and the destination is fixed;
the probe never downloads a file, logs in, or publishes a message.
A successful synthetic reply or even a successful real protocol probe
is not proof of sustained throughput or authenticated API readiness.

## Scheduling and evidence

PostgreSQL stores probe ID/token, owner, route revision, layer, result,
start/end UTC timestamps and monotonic elapsed duration. The fixed layer
identifies the target type. Recent history exposes only the current
revision, up to 40 samples. At most 400 samples per proxy are retained
across revisions. A conditional claim imposes a five-minute interval
for the unchanged route; a crash recovers when that interval expires.
Route updates and configuration changes invalidate an old claim.
A token and revision check in the evidence transaction prevents stale
results from being recorded or returned as current. Native minute
scheduler selects up to two due opt-in routes per pass. No transaction
is held over a network request. A new route/configuration can become
due immediately. This is not a globally coordinated network rate limiter.

## Scope and verification

Local-only validation on 2026-12-04 with Laravel Rust 0.1.6:
50 library, 5 isolated PostgreSQL and 4 proxy registry tests passed.
Tests include encrypted owner/revision binding, cross-owner assignment,
disabled routes, deletion, no-auth and password handshake, authentication
rejection, TCP/DC failure classification, synthetic resPQ, malformed
response parsing and stale result/duplicate probe claim rejection.
Strict all-target Clippy passed in both default and Grammers builds.
The additive registry migration ran successfully on the dedicated development database; proxy:list --help passed.
The simulator never forwards a connection to an external Telegram DC.

Still open: authenticated Telegram API diagnostics, fixed HTTPS targets,
external DNS/DoH, gateway and retransmission diagnostics, multi-DC
selection, administrative browser UI, independent security review,
successful live proxy handoff and real network validation. The scheduler
has not been deployed or enabled against real proxies. No live probe
was run. The comprehensive application regression suite was not rerun
after the framework upgrade in this increment. See ROXI-09B for additional
probe evidence and scheduling acceptance.

## Extended diagnostics (ROXI-09A.13–18)

Run `proxy:probe USER_ID PROXY_ID --extended` for additional observations.
The existing five-minute claim applies to both probe modes. Scheduled
probes continue to use the lightweight TCP/SOCKS5/DC2/MTProto mode;
extended probes are explicit operator actions, not a background benchmark.

Fixed destinations: Telegram Bot API, Telegram Web, Google generate_204,
Cloudflare trace, and Cloudflare's 1.1.1.1 HTTPS endpoint. Reqwest uses the
existing Rustls ring implementation, a SOCKS5h route, strict TLS certificate
and hostname validation, no system proxy fallback, no redirects and no
retries. Username/password bytes match the existing Grammers semantics.
An HTTP response other than 407 indicates HTTPS reachability, not API
authorization or a successful authenticated Telegram request. Store the
status separately. Two concurrent HTTPS requests maximum, with a five-second
deadline per request; the five fixed HEAD requests run in three batches.

The destination DNS check uses the application's own system resolver for
api.telegram.org. This explicit diagnostic can emit a local DNS query and
is distinct from the DNS used by the SOCKS5h HTTPS path. DoH sends a fixed
A query through the same selected proxy to https://1.1.1.1/dns-query and
requires status 200, DNS JSON content type, a matching question, non-truncated
successful response and at least one valid matching IPv4 answer. The body
is capped at 16 KiB; CNAME-only responses do not pass.

The lowest-metric usable IPv4 default gateway is derived from /proc/net/route.
A bounded ping to that address alone is attempted without a shell or privilege
escalation; ICMP silence is not proof of an unavailable gateway. Missing
ping, unsupported platform or insufficient permission are skipped. The
/proc/net/snmp TCP OutSegs and RetransSegs deltas describe the application's
network namespace across the extended probe window, including unrelated
traffic. Counter resets or missing counters yield skipped; these values
are not attributed to the proxy or used to estimate transfer speed.

The additive migration introduces fixed layers and typed nullable HTTP,
DNS and TCP evidence columns. Existing probe rows remain compatible;
history is owner-scoped and filtered to the current route revision, and the
existing probe token fences stale results. No credentials, resolved IPs,
response bodies or raw network errors are stored. No automatic route changes.

Local validation (2026-12-04): 53 library + 5 isolated database + 5 registry
tests passed. New tests cover fixed-target SOCKS5 failure without direct
fallback, bounded DNS response parsing, gateway/counter parsing and reset
handling, and typed extended history isolation and schema constraints.
Positive TLS/HTTPS/DoH interoperability, actual ICMP and live network
verification remain pending. A proposed local test-certificate generation
command was blocked by the execution safety check and was not executed.
No live probes or external DNS/gateway requests were issued for validation.
Authenticated Telegram RPC diagnostics and administrative browser UI remain
separate open release gates.

## Positive local TLS/HTTPS/DoH acceptance (2026-12-06)

The previous positive TLS fixture blocker is resolved. The test-only
SOCKS5 peer terminates TLS locally after asserting the exact CONNECT
hostname or IPv4 address and port; it never resolves or forwards those
external destinations. The production client-builder configuration is
shared with the tests. The only trust override is in the positive test
client, using an ephemeral private CA generated with OpenSSL in a
private temporary directory; no system trust store is modified, and
no certificate or key is committed. A fresh CA and leaf are generated
per test. The additional pinned tokio-rustls dependency is dev-only
and uses the version already present in Cargo.lock.

Four new tests cover successful authenticated SOCKS5 + TLS + HEAD,
raw percent-escaped SOCKS credentials, HTTP 204/407 classification,
observed but unfollowed 302, rejection of an untrusted CA and hostname
mismatch, valid IP-SAN TLS and DNS JSON A answer, non-200 status,
wrong media type, invalid IPv4 answer, oversized Content-Length and
oversized chunked response. The existing failure/no-fallback and
parser/host tests remain unchanged. The production network policy is
unchanged: strict certificate/hostname validation, fixed targets,
no redirects/retries or direct fallback. Run with OpenSSL available:

```bash
cargo test --locked --offline --lib proxy_probe::extended -- --test-threads=1
```

PID 246903: seven tests passed, zero failures (four new TLS tests and
three existing extended diagnostics tests). PID 251420: default library
79 passed, zero failures, one optional fixture ignored; 10 PostgreSQL
proxy registry tests passed, zero failures. Grammers-enabled library:
116 passed, zero failures, two subprocess fixtures ignored. Both
regression builds and the formatting/diff checks completed with exit 0.
Total: 126 distinct passing tests (212 passing executions including
repeated tests across configurations and the initial focused run). The loopback
fixture verifies protocol behavior, not reachability of live services,
authenticated Telegram RPC, actual destination DNS/gateway observations,
or production proxy availability. No live credentials, environment,
network configuration, schema migration or external probe changed.

## ROXI-09B follow-up

See [PROBE-EVIDENCE.md](PROBE-EVIDENCE.md) for the new durable run history, global admission, recovery and availability contract. The previous 400-sample retention policy is superseded by 300 complete terminal run groups; the 40-sample history display remains.


## Final local security hardening (2026-12-06)

Before building the extended HTTP client, require the same pinned
hyper-util matcher used by Reqwest to recognize the exact SOCKS5h scheme,
host, port and raw credentials. Some malformed URL authorities are
accepted by the URL parser but silently dropped by the HTTP matcher;
these are rejected without attempting network I/O. The private route
control rechecks its pinned directory owner/mode before every read and
after reading. CLI output and errors, ciphertext replay and owner
isolation are covered by new regressions. See
[PHASE-09-ACCEPTANCE.md](PHASE-09-ACCEPTANCE.md) for actual test results,
operational logging/SSRF boundaries and remaining release work.
