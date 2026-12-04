# Transfer quality of service (ROXI-07F)

## Account scheduling

The existing exclusive, restored Telegram account runtime remains the only
sender. The registry permits only one authorized session per Telegram account,
and ownership fencing excludes another worker. PostgreSQL remains the durable
queue; no duplicate Laravel/Redis queue or new session is introduced.

The worker selects one eligible dispatch at a time using a weighted,
work-conserving rotation: download, upload, download, publication, download,
upload. With every class continuously eligible this allocates 3/2/1 dispatches
per six selections, respectively. Empty, disabled or temporarily ineligible
classes are skipped. Within a class, the existing eligibility SQL and oldest
updated_at/id ordering remain unchanged. The cursor is in-memory and resets
on worker restart; work state remains durable. This is fairness at batch
boundaries, not equal wire bytes or a latency guarantee. Publication includes
full destination verification and is currently non-preemptible.

An example operator command (replace the positional arguments with the
authorized account's local user ID, session ID and API ID):

```bash
cargo run --locked --features grammers-client -- telegram:forward USER_ID SESSION_ID API_ID \
  --download --publish --adaptive --width 4 --download-width 2 \
  --account-rpc-limit 4 --bulk-kib-per-second 2048
```

The account RPC cap is 1..8 (default 8), applied to both requested widths
and the adaptive controller ceiling. Download width remains at most 4;
upload width at most 8. The runtime still processes one batch at a time.
The cap concerns dispatched part RPCs, not arbitrary underlying network
operations, authentication or other processes outside this application.

Optional bulk pacing charges the maximum payload envelope, 512 KiB per
requested part RPC, for upload and remote cache-fill batches together. The
next batch is ineligible until that elapsed interval has passed. A rate of
0 disables pacing (default, preserving previous throughput); valid nonzero
values are 64..1048576 KiB/s. No DB transaction or transfer lease is held
while waiting. Publication/recovery can still proceed when part batches
are rate-gated. Publication verification and HTTP egress are not paced by
this setting; it is not an instantaneous wire-bandwidth guarantee. Since
the pacing state is in-memory it does not persist across worker restart.
Existing persisted retry deadlines and uncertain-result shutdown remain
mandatory. --once now means one selected dispatch attempt, or none if no
class is eligible.

## HTTP admission

Four simultaneous verified-source streams per web process remain the total
cap. Two permits are reserved for bounded interactive Range requests and
two for bulk reads. Each authenticated owner can hold at most one permit
in each lane. The permit is released when the verified-source snapshot is
dropped, including failed opens and completed/aborted responses. There is
no queue wait under an owner/database lock. Saturation returns the existing
503 response. Only explicit single bounded or suffix ranges of at most
2 MiB receive the interactive lane; open-ended ranges, full requests,
multipart ranges and If-Range requests remain bulk. Authorization, digest
checks, exact range semantics, private/no-store and attachment-only headers
are unchanged. The existing stable exclusive per-object lock still excludes
simultaneous reads of the same storage object. Local verified data only:
this does not make an unrehydrated remote object playable immediately.

The reserved lane is a foundation for the future authorized media endpoint,
not a music player or a guarantee of remote streaming capacity. The current
system has no deployed playback route; no MIME/inline delivery policy was
changed. The limit is per web process, not global across multiple hosts or
workers. This increment does not implement a global network allocator,
multi-account fairness, cross-process HTTP capacity, actual playback latency
SLO, bandwidth shaping of publication verification, or A/B network
benchmarks.

## Validation

- 45 library tests passed, including four deterministic QoS unit tests:
  weighted rotation, pacing, lane isolation and conservative range classification.
- Seven existing local simulator cache regression tests passed, covering
  cancellation, retry/FloodWait, quota, LRU, integrity and durable resume.
- The integration test qos_fair_account_dispatch_and_reserved_http_range passed.
  The fixture uses isolated PostgreSQL, private spool and a local
  TCP simulator. It creates three transfers on one account, exercises actual
  eligible queue selection, interleaves cache-fill/upload/publication, verifies
  hashes and checks HTTP range admission while a bulk source is held.
- Strict Grammers-enabled Clippy and compile checks passed on implementation.
- No live Telegram RPC, external benchmark, production worker restart,
  migration, branch, worktree, commit or push was required.
