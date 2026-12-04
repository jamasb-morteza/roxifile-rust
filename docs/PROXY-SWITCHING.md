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
