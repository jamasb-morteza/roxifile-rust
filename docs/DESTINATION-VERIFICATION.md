# Supervised destination verification (ROXI-08D)

The currently supported destination is the bound personal account's Saved
Messages in its verified home DC. A successful multipart upload or sendMedia
response is not sufficient to mark a file complete.

## Verification levels

1. **Publication receipt:** the durable random_id intent and positive Telegram
   message ID identify a candidate. The receipt alone proves neither metadata
   nor bytes and must not expose a catalog file.
2. **Metadata verification:** get the exact message by ID from the bound
   account. Require the expected Saved Messages peer, message ID, nonzero
   document ID, home DC, exact size, deterministic filename and publication
   caption. Reject missing/ambiguous filename attributes and empty references
   in the real adapter. The observed locator is persisted, and the transfer
   enters verifying; the source remains retained.
3. **Full byte verification:** read in bounded 512 KiB chunks, require the exact
   length of every response, and calculate full SHA-256 against the immutable
   source digest. No full-file allocation and no extra download spool.
4. **Final observation and commit:** inspect the same message again after the
   checksum scan. Require the same account, message, document, DC, metadata and
   size. Only a fenced transaction that revalidates authorization and commits
   matching digest/size evidence plus the catalog may enter completed.

The extra final inspection reduces the chance of accepting a message replaced
during verification; it is not an atomic lock on Telegram or a guarantee of
future remote availability. Metadata-only success never qualifies for cleanup.

## Expired file references

The actual Grammers adapter maps only FILE_REFERENCE_EXPIRED into a dedicated
FileReferenceExpired error. The verification loop may refresh at most twice
per verification attempt (total, not per chunk). It revalidates session scope,
renews the lease, fetches the same message and checks the immutable locator and
metadata contract again. The SHA-256 state and verified prefix stay in memory;
only the failed offset is retried using the new reference. Nothing is sent or
published again. If the refreshed message points to another document, the
reference fails repeatedly, or any verification fails, the worker stops and
retains source bytes in needs_review (or the durable unfinished state if DB
persistence fails).

No immediate retry is introduced for other errors, including FLOOD_WAIT,
invalid references, authorization errors, timeouts, missing documents or
digest mismatch. Publication-specific durable account-wide cooldown remains
pending. The remote download-cache engine already refetches the reference
each tick; its existing retry policy is unchanged by this increment.

## Supervised recovery

Use the existing read-only operator command once prior ownership is settled:

```bash
cargo run --locked --features grammers-client -- \
  telegram:verify-publication USER_ID SESSION_ID API_ID TRANSFER_ID [MESSAGE_ID]
```

With a saved receipt the message ID can be omitted. Without a receipt the
operator must identify a candidate message explicitly. A supplied ID cannot
replace an existing receipt. The full digest is recomputed from offset zero
on a new verification attempt; no partially verified checksum is persisted
across process restarts. No deletion, new publication or automatic search of
the user's Telegram history is performed.

## Validation scope

Local tests use synthetic account IDs and local PostgreSQL, fake transport
and TCP simulator. Dedicated cases cover an expired reference on the second
chunk, two-refresh limit, substituted document during refresh, changed
document after reading, wrong message/DC/name/caption/size/missing document,
and no immediate refresh or resend on FloodWait. The actual Grammers error
classification is separately unit tested. Existing full checksum, wrong
account, corrupted bytes, short reads, duplicate receipts, catalog rollback
and no-resend checks remain in the regression suite.

Live Telegram reference refresh, actual destination interoperability,
cross-DC/CDN, channel/bot destinations and publication-specific durable
cooldown remain release gates. No live RPC or external network benchmark
is part of this increment.

Final evidence: 29 provider, 49 library and 35 simulator tests passed (113 total, 0 failures, 3 dedicated simulator fixtures ignored). Strict all-target Clippy passed with and without Grammers; rustfmt and git diff checks passed. No schema migration was needed.

## 2026-12-06 — Destination readiness before publication (ROXI-08C.07)

New publications now require a read-only preflight after the local source
and ACK ledger verification and before recording a durable publication
intent. The real adapter invokes users.getUsers(InputUserSelf) in the
bound DC, checks one matching full personal self account (not deleted,
bot, or partial), then checks Saved Messages history using InputPeerSelf
and a limit of one. Empty normal history is allowed. No message content
is persisted or logged. The combined preflight deadline is 30 seconds.
Ownership and persisted provider restrictions are checked between RPCs;
typed provider restrictions are recorded through the existing RPC
boundary. The intent transaction revalidates local eligibility after
the read-only probe; no database lock spans the remote I/O.

Failed preflight does not create an intent, SendMedia, message receipt
or catalog entry; the pre-intent lease is conditionally released and
source/ACKs retained. Existing recovery of a previously published
message remains unchanged. This check is not evidence that temporary
multipart parts have not expired, nor a guarantee that a subsequent
write will succeed. The real publication response and full destination
hash remain authoritative. Two additional read-only calls per new
publication have not been benchmarked on live MTProto.

Two provider tests verify restrictions and changes to authorization or
cancellation during the probe; two TCP simulator cases verify refusal
and FloodWait preserve the ready checkpoint. Initial combined simulator
case reused a unique authorized account ID; splitting into separate
test transactions fixed the fixture. PID 207554 completed successfully:
34 provider, 112 feature library and 157 simulator tests (303 distinct),
26 ignored opt-in/subprocess entries, zero final failures. Four focused
test runs also passed. Rustfmt and git diff checks passed. Live QA
destination readiness and remote part retention remain open.
