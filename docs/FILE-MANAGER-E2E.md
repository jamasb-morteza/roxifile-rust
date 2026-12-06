# ROXI-10A — Authenticated File Manager local acceptance

Date: 2026-12-06. Local browser-to-application E2E: PASS.
Production release: NOT READY (live provider and operational gates remain).

## Reproduce

From the repository, with the installed PostgreSQL tools, Node.js and
Chromium (or CHROMIUM set to an installed executable):

```bash
npm run build
scripts/qa-crash-local.sh --file-manager-e2e
```

The test is opt-in and compiled only without the Grammers feature. The
existing disposable-cluster harness provisions PostgreSQL using a private
Unix socket with TCP listening disabled. Before migrations, the test
verifies the database, role, socket location and disabled TCP listener.
The actual application binary runs in the disposable directory with a
cleared inherited environment, explicit test configuration, a private
spool, memory sessions/cache, sync queue and no repository .env. Only
built assets and resources are linked for reading. A new Chromium profile,
loopback server and deterministic synthetic file are used. External
HTTPS is blocked in Chromium and non-loopback DNS is disabled by the
fixture. The browser's login form uses a disposable factory account
and real session/CSRF handling. A separate factory user provides real
foreign-owner HTTP checks.

The test-only worker uses the normal multipart pipeline, publication,
verification, cache fill, retirement and deletion-settlement functions
with the loopback Telegram simulator adapter. PostgreSQL commits are
visible across the actual server process and worker. Worker operations
are deliberately orchestrated by the test rather than a deployed queue
consumer or scheduler. No fixture API replaces catalog, authentication,
TUS, downloads or purge endpoints.

## Verified lifecycle

1. Browser login, create two folders and navigate into the upload folder.
2. Select the synthetic storage connection and actual file input.
   Observe browser POST /tus and PATCH /tus/...; wait for committed ingress.
3. Three multipart saves, one provider publication, exact SHA-256
   verification, committed catalog entry in the chosen folder.
4. Retire the verified source before preparing download. Browser
   download preparation triggers a durable cache request; the worker
   fills from the simulator. The actual Chromium download must complete
   under the original filename with every byte matching the source.
5. Rename the file, copy to the second folder with an independent name,
   move the original, select both, trash and restore through global trash.
   Original parent location is visible and both entries reappear in
   their existing parent.
6. Guest download rejected (401); separately authenticated other owner
   download rejected (404) and their global trash remains empty.
7. Trash both again, require typed PERMANENTLY_DELETE confirmation.
   Purge the copy: zero provider deletion requests. Purge the final
   reference: one pending request, with no simulator deletion yet.
   The browser sees the pending receipt. After browser success, explicitly
   settle provider deletion/absence, remove cache and record reclaimed
   receipt. Exactly one publication and one provider deletion; zero
   remaining reserved bytes.

The first run (PID 346263) reached real login and folder creation but
failed due to a malformed selector in the new browser harness; fixed.
PID 347784 passed the complete E2E (12.68 s). Fresh production asset
build and PID 349222 passed the entire E2E again (12.63 s), followed by
14/14 catalog tests, zero frontend lint warnings/errors, targeted format,
Rust format, shell syntax and git diff checks. Final run exit 0.
15 distinct top-level tests, 16 passing executions across the two
successful runs; zero final failures. The new E2E is one test with many
assertions, not 12 separate tests.

## Release boundaries

No live Telegram or Grammers RPC, actual deployed worker/queue service,
multi-host production topology, high-volume browser workload, independent
security audit or cross-browser/manual gesture signoff. This accepts the
local core file lifecycle, not every possible File Manager interaction;
existing targeted browser fixtures cover additional keyboard, preview,
metadata and drag/drop scenarios. Browser sees pending deletion; final
provider absence/cache reclamation is verified in the worker and DB
rather than through a subsequent browser refresh. Existing destructive
limits and explicit worker policy remain. No production application
logic or development DB changed by this increment. Existing uncommitted
work preserved; no branch/worktree, commit or push.
