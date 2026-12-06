# Controlled SOCKS5 changes (ROXI-08B)

## Operator contract

Only the existing foreground, explicitly authorized `telegram:forward`
worker supports this control. A normal prompt-based proxy or an explicitly
selected direct connection retains its existing behavior. To opt in to
proxy switching, create a private directory owned by the worker's Unix
user (0700), containing a regular, single-link file (0600) with one
SOCKS5 URL and optional trailing newline. The URL must have a host and
nonzero explicit port. Credentials, if needed, belong only in this private
file, not arguments, chat, shell history, source control or logs.

Example with two non-secret loopback proxy endpoints:

```bash
cd /home/jamasb/Projects/Personal/roxifile-rust
install -d -m 700 storage/app/private/proxy-control
(
  umask 077
  next=$(mktemp storage/app/private/proxy-control/route.XXXXXX)
  printf '%s\n' 'socks5://127.0.0.1:2080' > "$next"
  mv -T -- "$next" storage/app/private/proxy-control/route
)
cargo run --locked --features grammers-client -- telegram:forward USER_ID SESSION_ID API_ID \
  --proxy-file "$PWD/storage/app/private/proxy-control/route" --download --publish
```

To request a switch while that worker runs (use another terminal):

```bash
(
  umask 077
  next=$(mktemp storage/app/private/proxy-control/route.XXXXXX)
  printf '%s\n' 'socks5://127.0.0.1:2081' > "$next"
  mv -T -- "$next" storage/app/private/proxy-control/route
)
```

These example commands do not start either proxy; both must be supplied by
the trusted local operator. Do not edit the route in place. The immediate
parent directory is pinned by file descriptor; replace the file in that
directory, not the directory itself. The control file is not watched by
any service unless the forwarding worker is already running with
`--proxy-file`. This option cannot be combined with `--direct`.
It is intentionally not an authenticated user/HTTP proxy configuration API.

## Safety and settlement

- Before dispatching each new unit of work, the worker reads the route file.
  On idle polls the check occurs at the existing interval (up to 500 ms
  between idle polls, not a wall-clock reconnect guarantee).
- A request arriving mid-batch waits for the current batch or publication/
  verification to settle. In-flight futures are not force-cancelled to
  satisfy a route change. A change during recovery/selection may take effect
  on the following dispatch boundary. Ctrl+C/SIGTERM retains the same
  cooperative drain semantics. Publication can take considerably longer.
- On change, the verified runtime becomes blocked, signals quit on the old
  Grammers pool and awaits its runner. Version 0.12.0's runner clears its
  connection channels and joins the connection tasks before returning.
  A timeout or failed join does not release the session lease or create a
  replacement pool. A healthy encrypted snapshot/home DC is required.
- The replacement uses the same in-process PostgreSQL session adapter and
  exact registry owner token/fence. There is no gap allowing a competing
  worker to acquire ownership, no duplicate login or auth-key import and
  no transfer generation change. The new pool has the new SOCKS5 URL and
  NoRetries policy. It must restore authorization and verify the same
  Telegram account, personal connection kind and home DC before dispatch.
  A DC/identity mismatch is rejected before recording authorization.
- On success, the worker resets the adaptive upload width conservatively,
  preserves the QoS rotation and pacing state, and rechecks the route before
  dispatch. Existing recovery/eligibility queries remain authoritative.
  Part ACKs, provider upload ID, generation, cache cursor and publication
  intent are not reset or modified by the proxy switch.
- A missing/invalid/insecure route file stops the worker at the next
  checkpoint; no direct fallback. A failed replacement stops the worker.
  A healthy joined shutdown releases its lease; an uncertain snapshot or
  unproven shutdown retains ownership for operator review. Never forcibly
  clear a stale owner token just because a process is no longer reachable.
- Existing uncertain/rejected upload results and publication ambiguity
  still require review; existing retry/FloodWait deadlines remain durable.
  A worker that encounters retry/review/failed outcomes stops as before,
  even when a new route was requested. Explicit restart with the corrected
  route is required, and is subject to existing durable eligibility rules.
  No immediate automatic failover, account cooldown bypass, blind replay
  or automatic re-publication is introduced.

## Validation scope

The installed Grammers 0.12.0 sender lifecycle and SOCKS5 parser were
inspected. Local validation on 2026-12-04 passed:

- Two URL/private-file tests: strict SOCKS5 parsing, atomic replacement,
  missing/unsafe file rejection and permission/link/size guards.
- One actual Grammers reconnect failure against a local SOCKS5 endpoint:
  old pool joined, no ownership gap or fence change, dispatch remained
  blocked, and the joined shutdown released the lease.
- Two PostgreSQL/spool simulator tests with separate loopback relays:
  change the route while two part requests are in flight, finish the batch,
  preserve upload ID/generation/ACKs, resume over the new relay and verify
  the final file once; an uncertain ACK instead pauses without replay.
- Five session regression tests and two existing lost-ACK regression
  tests; strict default and Grammers-enabled all-target Clippy passed.

The relays forward the simulator's test protocol, not Telegram MTProto.
They do not demonstrate a successful real SOCKS5/MTProto handshake. This implementation is an operator-controlled candidate, not a
production supervisor or a remote Telegram interoperability certification.
Successful live MTProto reconnection across two proxies, remote part
retention, failure during a real send, full publication/verification drain,
automatic health-based failover, multi-host recovery and production
operation remain release gates. No live Telegram account was contacted in
this increment.

## 2026-12-06 — Reconnect final identity guard and local drain acceptance

Reconnect confirmation is now separate from interactive authorization.
After the actual identity RPC, the runtime rechecks ownership and durable
provider readiness, then atomically confirms the same account, kind, DC,
owner token/fence, heartbeat and authorized snapshot in PostgreSQL. The
final predicate rejects any authentication, invalid-session, migration
or future FloodWait restriction. It updates only updated_at and never
clears a restriction or rewrites identity. The runtime remains blocked
unless confirmation succeeds. This closes a race where interactive
authorization could erase a restriction recorded during reconnect.

The focused Runtime test supplies synthetic post-get_me observations to
the same completion function, rejecting wrong account/kind/DC and late
authentication/FloodWait; it also exercises the atomic registry predicate
directly, verifies snapshot/fence preservation and successful matching
clean confirmation. This is not a successful live MTProto handshake.

The simulator client now routes publication, inspection and read calls
through its configured SOCKS5 proxy (previously these test-only calls
connected directly to the simulator). The new test changes its private
control file and owner-scoped assignment while a verification read is
held, drains the existing publication on route A, then uses route B to
fill cache. Another switch during an admitted read preserves the first
1 MiB; route C reads just the remaining two ranges, verifies exact
bytes, and leaves the original generation, provider binding and session
fence unchanged. Counts: 11/4/3 actual loopback SOCKS5 connections,
four uploads, one publication. The test drives dispatch boundaries
explicitly, not the actual Grammers reconnect command.

```bash
cargo test --locked --offline --lib --features grammers-client reconnect_identity_completion -- --test-threads=1
cargo test --locked --offline --test telegram_simulator proxy_switch_drains_publication -- --nocapture --test-threads=1
```

PIDs 190934 and 192794: both focused tests passed. PID 195196:
112 feature-library, six proxy, four interrupted, two expired verification,
one abandoned cache read, 32 provider and three session tests passed.
160 distinct passing, 162 successful executions including the focused
reruns, zero failures, two standalone library subprocess fixtures
ignored. Rustfmt and diff checks passed.

ROXI-08B.06/.07 still require successful authenticated MTProto reconnect
and actual remote multipart retention on explicitly approved isolated QA
routes. No live account contacted. No schema or environment change.
