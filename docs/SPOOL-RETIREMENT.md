# Spool retirement (ROXI-08E)

The dedicated private spool is not the remote file catalog. Retirement
removes only generated local source bytes, never Telegram messages,
storage objects, file entries, ACK history or stable lock inodes.

## Retirement policy

- Verified success: retain the source by default. An operator can request
  retirement of an owner-bound completed Telegram object with a durable
  message receipt, verified size/hash and matching storage object.
  Do not retire a sole usable source just to reduce disk pressure;
  confirm remote availability before opting in.
- Cancellation and expiration: cancellation fences both ingress and
  forwarding. A scheduled pass settles managed cancellations only under
  the stable per-object filesystem lock, with no publication intent,
  no observed file, no ingress owner, no live finalization owner and no
  unacknowledged claim in **any** generation. An incomplete expired TUS
  resource is first fenced by the existing expiry task. Completed ingress
  does not expire merely because its TUS TTL elapsed.
- Existing explicit cleanup intents: a bounded pass discovers terminal
  cleanup_pending rows and retries expired cleanup leases. Cancelled rows
  with unresolved claims are refused even if previously marked cancelled.
- Failed verification, uncertain publication, unresolved remote part
  claims, active transfers and unknown files are never automatic retirement
  conditions. No age-only or disk-pressure-only deletion policy is enabled.

A user cancellation that has unresolved remote claims stays
cancellation_requested; expiry or a free local lock does not prove a
remote RPC settled. The forwarding worker can record exact ACKs from the
batch admitted before cancellation. It drains that batch and exits without
admitting another batch or starting publication. Retirement can proceed once
the ledger has no unacknowledged claims and the stable file lock is free.
A lost reply, worker exit, or unresolved claim from an earlier generation
keeps the cancellation pending and its source reservation intact. Managed
cancellations with unresolved claims cannot acquire a settlement lease.

## Scheduler and crash recovery

The native scheduler registers retire_spools every minute alongside TUS
expiry and cache pruning. Each pass considers at most 32 settlement
candidates and 32 pending cleanup candidates. Multiple scheduler runners
are protected by conditional row updates, transfer fences and the stable
flock. A failed cleanup retains its intent and 60-second lease; after
expiry the next pass may try again. A blocked settlement is rotated to
the back of the candidate order. No transaction spans Telegram RPCs.

The database root identity and configured budget must match the opened
private directory (except read-only `spool:audit-orphans` prior to the
first spool reservation, which verifies the opened root via `check_root()`,
scans without creating/anchoring `upload_spool_budget`, reports
`budget_initialized: false`, and still fails closed if any spool-backed
`upload_transfers`, `download_cache`, or `source_repairs` row exists). The cleanup path obtains the same stable flock as
ingress, forwarding reads and HTTP downloads. It rechecks current fenced
ownership and terminal state, validates the generated private filename,
unlinks only the source .data file without following links, fsyncs the
directory, then writes the cleanup receipt. An already absent source is
safe only for a durable terminal cleanup intent. Quota stays reserved
until the receipt commits. A crash after unlink but before commit is
therefore recoverable. An active HTTP reader holding the lock can finish;
cleanup waits for a later scheduler pass. The lock inode remains.

Run the scheduler as part of the application deployment; it has not
been started by this development increment. It is not a distributed
filesystem or multi-host cleanup protocol.

## Local operator commands

Request explicit retirement after confirming the verified remote file can
be recovered:

```bash
cargo run --locked --features grammers-client -- spool:retire USER_ID TRANSFER_ID
```

This only records the intent. The scheduler completes the deletion.
When cleanup settles, the remote download cache can rehydrate the
verified object; the full checksum and per-part digests still apply.

Read-only orphan inventory:

```bash
cargo run --locked --features grammers-client -- spool:audit-orphans
```

Follow the printed --after cursor for subsequent pages. Up to 128
canonical UUID/suffix names are checked per page, with bounded memory
but a directory scan per page. Unowned canonical data/cache/lock files,
data remaining after a cleaned receipt, and cache files with no cache
reservation are review candidates. Known stable lock files are normal.
Other names are counted as unrecognized. This is not a consistent
filesystem/database snapshot; do not treat a candidate as proof it is
safe to delete. An orphan may be a consequence of database restore,
an interrupted migration, or a retained copy. Unknown files are
preserved for explicit operator investigation. No quarantine move or
automatic deletion of unowned entries is implemented.

## Validation

2026-12-04: five focused local retirement tests passed: incomplete TUS
expiry with held lock and quota, cancellation with uncertain claims,
expired cleanup lease after unlink/fsync, orphan audit and wrong root,
and completed source retirement with held HTTP source plus simulated
remote rehydration. Regression: 16 persistent-spool, 12 durable-ledger,
29 provider and 5 TUS HTTP tests passed; the targeted simulator test
adds one (63 distinct tests total). Strict all-target Clippy passed
with and without Grammers. No production service was started or
existing user spool retired in this increment.

The unlink/receipt crash boundary is simulated, not a new actual process
kill/power-loss test. Unowned-file recovery remains operator-assisted;
live Telegram rehydration, independent multi-host storage, automatic
successful-source retention policy and uncertain remote drain remain
release gates. No new schema migration is necessary.

## Phase 8 integrated acceptance — 2026-12-06

The expanded actual pre-receipt publication SIGKILL test demonstrates
failed hash verification preserves source and reservation, successful
fresh reconciliation of the existing message permits explicit retirement,
an active reader defers cleanup, and stable lock inode and catalog survive.
Quota is released once; exact cache bytes rehydrate without new
publication or provider deletion. See PHASE-08-ACCEPTANCE.md for the
201-test current-build local gate run. Actual power-loss durability,
production host reboot and authenticated remote rehydration remain open.
