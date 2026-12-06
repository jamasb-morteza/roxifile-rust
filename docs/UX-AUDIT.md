# Product UX acceptance and capability audit

Date: 2026-12-06. Scope: ROXI-UX-01 and ROXI-UX-12 local design/interaction gate. This is a retrospective capability audit against the actual Rust routes and frontend, not a production release or complete accessibility certification. See PRODUCT-UX.md and ROADMAP.md for prior execution evidence.

## Capability and navigation map

Only implemented authenticated capabilities are registered in the production workspace registry. Files is the sole production workspace. Music and Gallery are separate capability-gated workspace modes in the isolated design fixture; Sharing belongs to Files, not a fourth mode.

| Entry / task | Existing route or contract | Availability and UX boundary |
|---|---|---|
| Home | GET / (Welcome) | Public, neutral RoxiFile entry, existing account/files links; no media marketing claims |
| Sign in / registration | GET and POST /login, /register; Google redirect/callback | Guest routes; conditional Google UI, account/auth middleware and throttle remain authoritative |
| Recovery / verification | /forgot-password, /reset-password/{token}, POST /reset-password, /verify-email and signed verification | Existing native account lifecycle; invalid/expired link fallback; no invented auth modes |
| My files | GET /files, /directories, /files/verified, /directories/{id}/breadcrumbs | Authenticated owner and visible-directory checks; cursor pagination, directory hierarchy |
| Recent / favorites | /files?collection=recent or favorites | Existing catalog collection scopes; not separate data stores |
| Matching content | /files?collection=duplicates | Contextual from file properties; not a mandatory global menu |
| Trash | /files?trash=1&trash_scope=all or directory scope | Existing owner checks; scoped/global listing, restore, purge and deletion status; typed purge confirmation retained |
| File operations | POST /directories, PATCH /directories/{id}, PATCH /files/{id}, POST /files/bulk, POST /files/{id}/copy, /files/purge | Existing catalog authorization, locks, revisions and atomic operations; selection and conflict recovery |
| Metadata and versions | /files/{id}/properties, /metadata, /favorite, /versions, /files/bulk-metadata | Existing metadata/revision and version contracts; no new API |
| Search | GET /search, /search/results, /search/saved, GET /search/saved/{id}/results; POST/PATCH/DELETE saved views | Owner-scoped discovery; advanced rules and saved views on demand |
| Upload | /tus, /tus/{id}, /tus/register, protected-metadata endpoint | Existing TUS/protected registration, exact offsets and bounded PATCH; destination/connection selection; no second engine |
| Transfers | /transfers/status, /transfers/history, POST /transfers/{id}/retry | Persistent compact status/history and controls, exact verification/retry; dual-stage progress |
| Download/preview | /files/{id}/download-status, /download, /preview, /preview-text, /playback-feedback | Existing authorized object-pinned delivery, Range/HEAD, cache and feedback. Optional measured browser stream from ready cache uses secure file picker; native fallback untracked |
| Offline copies | /files/offline-owner and authorized download | Contextual per-file OPFS when supported; browser-local account scope; no global offline library claim |
| Account | GET /account, PATCH /account/profile, PUT /account/password, POST /account/confirm-password, /account/revoke-other-sessions, /logout | Native auth and recent-password boundary; real settings and session inventory |
| Storage and advanced | GET /files/quota, account connection props, browser StorageManager.estimate | Read-only actual quota and connection details; browser estimate is not account quota; real theme/locale controls. No fake quota edit, proxy editor or Telegram setup |
| Error | existing Error Inertia rendering contract | Localized heading, actual supplied status/message, valid home/files recovery links |
| Music | fixture-only /music | Phase 16 API, authorization, sync, durable playlist/history, restore, offline and release integration pending |
| Gallery | fixture-only /gallery | Authorized index/thumbnail, capture metadata, durable album/media lifecycle and release integration pending |
| Sharing and workspaces | fixture-only /sharing and /workspaces | Phase 15 real grant issuance/consumption, access checks, atomic usage limits, upload-only requests, collaboration, independent copies and encrypted sharing pending |

## Task flows and acceptance

- Files: open folder or collection, create folder/upload, inspect/edit/select/copy/move, preview or download, manage offline copy and versions, recover from trash or explicitly purge. File/Directory IDs and byte counts remain exact strings. No optimistic authorization or false durable completion.
- Search: query, advanced filters, AND/OR rule editor, save/edit/delete view, follow actual result and cursor navigation. Loading, empty, retry and error states present.
- Transfers: persistent shell slot, filter by upload/download/history, inspect details, cancel/retry according to actual states; browser ingress/Telegram confirmation and cache/browser receipt share a two-layer track. Browser-saved state requires successful file close; unsupported browsers keep native fallback.
- Account: isolated profile/password/current-password/session controls, storage usage, connection inventory and advanced device preferences. Destructive/sensitive actions retain existing proofs.
- Media/sharing: isolated UI-only presentation using actual browser audio/video and sample data; preserve persistent player and transfer slots, contextual queue/metadata, confirmed access changes and distinct upload-only request semantics. No actual issued share or durable album/playlist state.
- Navigation: production Files, Recent additions, Favorites, Search, Trash and Account have real routes. Offline and duplicate content are contextual. No placeholder Music/Gallery/Sharing navigation in production. Inertia links retained. Keyboard skip link focuses scroll region without changing URL. Mobile drawer uses modal and restores focus. Account/Files/Search share persistent shell.

## Local validation matrix

Chromium test fixture exercises compiled production assets with controlled HTTP/Inertia responses (not live production Rust/Telegram), plus separate compiled media/sharing design fixture with generated assets. Each matrix includes 6 views × 4 configurations: desktop 1280x800 EN light, narrow 320x568 EN dark, 390x844 FA light, desktop 1280x800 FA dark. Production views: Welcome, Error, Login, Files, Search, Account. Isolated views: Music, Gallery, Albums, Sharing, File requests, Workspace. 48/48 combinations passed; one visible main and H1 each, no unintended horizontal overflow or overlapping shell slots, sampled computed CSS semantic-token contrast, and no unnamed focusable controls among audited AX roles (button/link/textbox/searchbox/combobox/checkbox/slider/spinbutton/radio/switch). Real Tab/Enter skip link and visible solid focus tested. Existing regression tests additionally cover system color preference, 390px mobile drawer/focus, dark RTL, catalog/preview/offline/account workflows, real fixture media playback, reduced motion and expanded player/transfer geometry. This is a focused smoke audit, not a full WCAG/assistive-technology audit.

Minimum sampled contrast against background: foreground 18.97:1, muted text 4.74:1, error text 7.21:1, focus ring 6.79:1, input border 3.23:1. Canvas sampled actual CSS tokens in Chromium. Does not assert every color pair (e.g. all badges, disabled states, photos or native control surfaces).

## Final refinements

- Replace stock animated WebGPU landing with simple product entry using existing routes; old terrain source/dependencies remain for separate cleanup, but assets are no longer in the production build.
- Error page respects shared theme/locale, localized status headings and unmodified server-provided error details.
- One shared AppearanceControls and root locale synchronization; initialized once, also responds to storage changes. Retained existing auth form names, CSRF, routes and theme preferences.
- Stronger neutral input/focus token contrast and separate danger-text color; preserve error background/border tokens.
- Shared shell skip-to-content and keyboard focus; no new backend routes, migrations or storage/transfer engines.

## Reproduction and evidence

Run from the existing repository (Node and Chromium installed; isolated design fixture additionally uses FFmpeg/libx264):
- `npm run types:check`
- `npx tsc --noEmit -p tests/frontend/music-fixture/tsconfig.json`
- `npm run test:frontend` — 60/60
- `npx vp lint resources/js tests/frontend` — 111 files, zero warnings/errors
- `npm run build`
- `npm run test:browser` — PID 823014 exit 0, including 24 production matrix combinations
- `node tests/frontend/music-browser.mjs` — PID 824853 exit 0, including 24 isolated matrix combinations
- `node tests/frontend/transfer-manager-browser.mjs` — PID 827202 exit 0 (81.92s including typecheck/unit/lint), measured-download and TUS recovery regression
- `git diff --check`

JSON evidence and screenshots on Omarchy:
- /tmp/roxifile-browser-ofRi64/ux-audit-production.json and ux-audit-*-fa-dark.png, plus original catalog/search/account/auth screenshots.
- /tmp/roxifile-music-evidence-824853/ux-audit-design.json and ux-audit-*-fa-dark.png, plus Music/Gallery/Sharing screenshots.

## Remaining release obligations

Local UX acceptance permits structural backend refactor ROXI-REF-03 onward. It does not close the product release gate or Phase 15/16/media feature tasks. Full live Rust integration, real Telegram/auth/mail, native OS picker and large-file/device validation remain separate. Full WCAG assessment (every interactive state, screen reader/manual keyboard, browser/device/touch matrix, localization of all server messages, all contrast pairs, zoom/text scaling) remains release QA. Fixture-only main bundle 581.29 kB warning remains; production build succeeded without that warning and no fixture sample data shipped. No changes to Git branch/worktree or commits/push.
