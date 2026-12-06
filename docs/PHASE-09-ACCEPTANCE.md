# Phase 09 — Local acceptance and scoped security review

Date: 2026-12-06. Scope: trusted operator CLI, managed proxy registry,
basic and extended diagnostics, durable scheduling and evidence. This is
a developer security review, not an independent penetration test or
Production release approval.

## Security findings and corrections

1. **Potential direct HTTPS fallback (fixed).** With locked Reqwest
   0.13.5, accepting a proxy URL does not guarantee its internal
   hyper-util 0.1.21 matcher can parse the corresponding HTTP authority.
   The new regression demonstrates a malformed host accepted by
   ProxyRoute and Reqwest::Proxy::all but silently dropped by the matcher.
   This could leave the client with no intercept. Before constructing the
   client, validate the serialized proxy URL using that same pinned
   matcher, exact SOCKS5h scheme, host, port and original credential bytes.
   An absent or different intercept makes the extended client unavailable;
   HTTPS/DoH samples are skipped rather than attempting direct requests.
   No external request was made to reproduce this issue. All four valid
   fixture routes (IPv4, IPv6, DNS, escaped credentials) remain accepted.
   Revalidate this contract when upgrading Reqwest/hyper-util.
2. **Private route directory permission drift (fixed).** The pinned
   directory was checked only at open. Recheck owner/mode 0700 before
   opening the route file and after reading, in addition to existing
   regular-file/owner/0600/single-link/no-symlink/size checks. The already
   open control rejects a permission downgrade and can resume after the
   operator restores 0700. This is not a defense against a compromised
   local account with filesystem control.
3. **Credential and ownership evidence (validated).** Authenticated
   ciphertext is bound to owner, proxy ID and revision. Old-revision and
   foreign-owner ciphertext substitution fails closed; assigned route
   cannot be decoded, probe records configuration_error, and no outage
   or network sample is fabricated. Foreign update/configure/delete and
   read/probe/history are denied or empty. CLI test captures stdout and
   stderr for create, failed-auth probe, list, history, runs, availability,
   unauthorized requests and malformed file. Synthetic username/password,
   route URL, listener IP and private filename are absent. Existing
   database constraints and owner predicates remain in place.

## Local acceptance criteria

| Area | Evidence |
| --- | --- |
| Registry isolation and credential storage | Encrypted envelope, same-owner assignment, cross-owner denial, revision replay rejection, private file permission checks. |
| Fixed network targets and fail-closed routing | Loopback SOCKS5 authentication and exact DC2 tunnel; matcher rejection, strict TLS/hostname, no direct fallback on proxy failure, redirects not followed, bounded DoH response. |
| Durable evidence and scheduling | Real SIGKILL and independent application pools, global/per-route admission, expiry, preserved cooldown, stale reply fencing, recovered scheduler callback. |
| Redaction and safe evidence | CLI stdout/stderr checks and constrained redacted evidence, current revision, unknown interruptions excluded from outage denominator. |
| Regression and repeatability | scripts/qa-phase-09-local.sh executes isolated database and registry tests, private crash cluster, default and Grammers library tests, formatting and shell/diff checks. |

## Boundaries and remaining release work

The operator selects a trusted SOCKS5 listener; it can intentionally be
loopback or a private address. This is not a public arbitrary-URL fetcher.
No proxy CRUD/probe HTTP routes are exposed. A future browser API must
enforce administrative authorization, CSRF, explicit approved egress and
DNS/SSRF policy; owner IDs alone are not authorization for untrusted clients.
Never expose these CLI operations directly to end users. Basic probes use
unauthenticated nonce validation, not authenticated Telegram RPC readiness.
The explicit extended mode performs a local DNS lookup and default
gateway ping; host TCP counters are not attributed to the proxy.

SOCKS5 username/password exchange is not encrypted by SOCKS5 itself.
Use a trusted private/protected route to the proxy. At-rest encryption
does not protect a compromised APP_KEY, privileged DB/filesystem access
or process memory. Do not put credentials in the operator-visible proxy
name. CLI redaction tests do not capture third-party logging: inspected
Reqwest/hyper-util separates auth from the intercepted URI, but Debug
logging can show the proxy endpoint and Grammers verbose RPC logs may
contain sensitive data. Use restricted production logs at info or higher,
avoid debug/trace and restrict log/telemetry access. Full log/telemetry
audit, independent security audit and platform egress isolation remain
release gates.

Live HTTPS/DoH/DNS/ICMP and authenticated MTProto, real proxy switching,
additional DCs, multi-host and deployed scheduler behavior, browser
administration and full app-wide security/performance review remain
unverified. Do not mark Phase 23 security release gates complete based on
this scoped review. Prior Phase 7/8 live and host-reboot blockers remain.

## Actual final execution

PID 296846: scripts/qa-phase-09-local.sh completed with exit code 0
in 135.31 seconds. Database: 5 passed; proxy registry: 12 passed;
private-cluster crash: 1 passed (two successful child invocations and
one intentional SIGKILL); default library: 81 passed, one subprocess
fixture ignored; Grammers library: 118 passed, two subprocess fixtures
ignored. Total 217 passing top-level executions across configurations
(including overlapping library tests), zero final failures. Rustfmt,
shell syntax and Git diff checks passed. The focused run PID 295656
passed all eight extended diagnostics tests. Initial PID 291076 had
one test assertion failure because the framework writes console.success
messages to stderr; fixed the fixture expectation, and PID 292187
passed all 12 registry tests. No production fault was inferred from
that assertion failure. New dependency hyper-util is the exact version
already locked for Reqwest; no version upgrade. No live probes, migration
of the development DB, service restart, or actual environment change.
No commit, push, branch or worktree. Prior uncommitted changes preserved.

**Local acceptance: PASS. Production release: NOT READY.** Continue
independent Core File Manager work while the documented live and
operational release gates remain open.
