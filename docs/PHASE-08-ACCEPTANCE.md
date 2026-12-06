# Phase 8 — Local acceptance (2026-12-06)

## Scope and reproducibility

Run on the development checkout with private test PostgreSQL, temporary
spool roots and a loopback TCP simulator:

```bash
scripts/qa-phase-08-local.sh
```

The runner uses locked offline Cargo builds, existing application test
fixtures and disposable Unix-socket-only database clusters for actual
process-crash tests. It stops on the first failure. No authenticated
MTProto call, actual user Telegram data, production database or main-host
restart is used. It is not a production deployment test.

## Gate evidence

| Gate | Local result | Evidence |
| --- | --- | --- |
| ROXI-08-GATE.01 | Pass | Actual committed-worker SIGKILL and PostgreSQL immediate restart, HTTP PATCH crash and offset recovery, pre-receipt publication crash, guarded Grammers worker ownership recovery and explicit exact-fence takeover. |
| ROXI-08-GATE.02 | Pass | Database ACK outage, incomplete TCP requests/ACKs/receipts, durable unknown claims and publication intent, read-only reconciliation of the existing message, no replay of unknown sends. |
| ROXI-08-GATE.03 | Pass | Exactly one simulated publication across pre-receipt crash, repeated verification failures and successful reconciliation, unique receipts/catalog records, stale-fence rejection. |
| ROXI-08-GATE.04 | Pass | Cancelled active HTTP transfer, settled cancellation/expiry, no cleanup of uncertain work, explicit verified retirement, stable file guard, quota retained until physical removal and receipt, verified cache rehydration. |
| ROXI-08-GATE.05 | Pass | Corrupt destination, metadata mismatch, short reads, reference replacement, stale verification and preflight restrictions cannot create completed catalog entries; subsequent successful reconciliation requires fresh complete SHA-256. |

## Integrated acceptance scenario

Extended local_publication_receipt_worker_crash_never_republishes. The
child reaches simulated provider success and is stopped by actual SIGKILL
before returning a receipt to the application. The original intent and
source digest survive; an expired lease becomes PublicationReview. No
second publication is eligible. A test-only bit flip in the simulator
content causes the operator's verification to fail, leaving no object or
file row, no cleanup permission, exact original source bytes and full
owner quota reservation. Restoring that fixture byte (not a remote repair
feature) allows the same message to be reconciled by reading offsets
0, 524288 and 1048576 and hashing the complete destination. Exactly three
part sends, one preflight, one publication and one file/object result.

The successful source remains retained by default. Explicit retirement
while a verified reader holds the original stable lock is deferred, and
the reader finishes successfully. After test-only cleanup lease expiry,
one retirement removes the data, retains the original lock inode and
releases quota. Repeating maintenance does nothing. Cache rehydration
reads all exact destination bytes and reserves its own quota without any
new upload/publication or provider deletion. This combines all five
gates using the same real crash and durable transfer.

```text
PUBLICATION_CRASH_RESULT worker_signal=9 publication_calls=1 pre_receipt_crash=true reconciled=true sha256_verified=true
PHASE08_INTEGRATED_RESULT corrupt_verification_rejected=true source_and_quota_retained=true full_reverification=true reader_blocks_cleanup=true stable_lock_preserved=true quota_released_once=true cache_rehydrated=true publications=1
PHASE08_LOCAL_ACCEPTANCE_RESULT passed=true live_mtproto=false actual_host_reboot=false
```

## Actual results

| Suite | Passed |
| --- | ---: |
| Private-cluster crash/outage/cancellation (six top-level cases) | 6 |
| Durable upload | 17 |
| Persistent spool | 17 |
| Telegram provider | 34 |
| Targeted simulator: interrupted TCP (4), retirement (1), cancellation (5), expired verification (2), corrupt destination (1), preflight (2) | 15 |
| Grammers-enabled library | 112 |
| Total distinct top-level tests | 201 |

PID 222476: initial three private-cluster cases passed. PID 229191:
full runner completed with exit code zero in 248.97 seconds. Total 204
successful top-level executions including the three preliminary reruns,
zero failures. Two library subprocess fixture entries ignored as
standalone tests (their parent tests exercise the subprocesses).
Rustfmt, Bash syntax and Git diff checks passed. Prior full simulator
regression from ROXI-08C.07 is separate evidence, not counted here.

## Remaining release blockers

All five local phase gates are accepted; Phase 8 is not Production-ready.
Four task-level checkboxes stay open: actual QA guest/host reboot
(.08A.06), successful authenticated MTProto reconnect and actual remote
part retention (.08B.06/.07), live destination readiness and temporary
part lifetime (.08C.07). Live remote uncertainty settlement, actual
deployment-wide hard stop, Redis HA and queue-worker restart, multi-host
ownership and real remote rehydration also remain release validation.
A simulator result never proves remote Telegram behavior. Stable
storage/lock identity changes must remain fail-closed. No production
algorithm or migration changed in this acceptance step; prior uncommitted
work preserved. No commit/push or new branch/worktree.

Phase 9 local implementation checklist already has 25/25 checked, but
positive TLS/live diagnostics, authenticated API and actual process-crash
probe evidence remain incomplete. Review those local gaps before advancing
to the remaining independent file-manager work.
