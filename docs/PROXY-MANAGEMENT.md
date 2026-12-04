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
