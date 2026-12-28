# Product UX acceptance and capability audit

Date: 2026-12-06. Scope: ROXI-UX-01 and ROXI-UX-12. The product UX gate was reopened after owner feedback. The earlier smoke checks cover compatibility and accessibility signals. Product acceptance requires observing complete tasks on the running app. See PRODUCT-UX.md and ROADMAP.md for prior execution evidence.

## Review criteria

- Make the primary task visible on arrival. Files should start close to the toolbar, a zero selection should take up no space, and the body of the file list should gain that space. The table header checkbox owns selection of loaded entries. Contextual actions and their count should appear together after selection.
- Give each navigation action one predictable home. Global destinations belong in the sidebar. Identity lives at its foot and opens account settings and sign-out. Local navigation handles folder paths and settings sections.
- Use borders to convey structure. Inputs, tables and transient panels need boundaries. Ordinary account content and search controls use alignment, spacing and section dividers.
- Follow actual prerequisites. Start from an account with no Telegram connection, find setup from upload, track pending authorization, and verify that an eligible connection becomes selectable. Live Telegram authorization and upload require an operator and a configured account.
- Evaluate the homepage and login as entry tasks. A guest should see the sign-in action before scrolling, and a returning account should see the files entry. Use one compact brand and appearance header, then the current task.
- Keep media acceptance tied to real data and routes. Music and Gallery have isolated interactive fixtures. End-to-end acceptance requires a signed-in user to open each workspace and use their own authorized media. Fixture playback and album interactions remain design evidence.

## Follow-up verification

The production-built frontend passed 28 Chromium combinations on synthetic responses. The browser suite checked a toolbar-to-table gap of at most 8 CSS pixels, absence of an empty selection toolbar, sidebar profile navigation and sign-out POST, and the Persian mobile drawer. The updated local web service returned HTTP 200 for Home, Login and the current application bundle. Signed-in journeys with real data, real Telegram authorization and upload, and production Music/Gallery remain open.

## Capability and navigation map

Only implemented authenticated capabilities are registered in the production workspace registry. Files is the sole production workspace. Music and Gallery are separate capability-gated workspace modes in the isolated design fixture; Sharing belongs to Files, not a fourth mode.

| Entry / task | Existing route or contract | Availability and UX boundary |
|---|---|---|
| Home | GET / (Welcome) | Guest sign-in and registration. Signed-in users get one workspace entry |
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
| Account | GET /account, PATCH /account/profile, PUT /account/password, POST /account/confirm-password, /account/revoke-other-sessions, /logout, /protection/devices*, /protection/trusted-recipients* | Native auth and recent-password boundary; profile menu owns account navigation and sign-out; Device keys section manages browser RSA-OAEP-3072 keys and trusted recipients |
| Administration | GET /admin, GET /admin/users, PATCH /admin/users/{id}, PATCH /admin/users/{id}/suspension | Verified administrator capability only; overview metrics, durable security audit log table, ordinary-user edit/verification and password-confirmed suspension |
| Storage and advanced | GET /files/quota, account connection props, browser StorageManager.estimate | Quota uses server totals, advanced storage uses the browser estimate, and appearance/preferences use real local state |
| Telegram setup and use | POST /account/connections; server CLI; transfer status and TUS | Account settings → Telegram connections creates a pending personal connection. The server operator authorizes it. Files → Upload → Storage connection lists eligible connections. |
| Error | existing Error Inertia rendering contract | Localized heading, actual supplied status/message, valid home/files recovery links |
| Music | GET /music, /media/tracks*, /media/playlists*, /media/stats | Production Music workspace registered in AppShell for library, favorites, playlists, stats and audio streaming |
| Gallery | GET /gallery, GET /media/gallery, /files/{id}/preview, /files/{id}/favorite | Production Gallery workspace registered in AppShell for owner-scoped verified photos and videos, lightbox viewer, favorites and metadata |
| Sharing | GET /sharing, /sharing/links*, /sharing/incoming, /sharing/requests* | Production Inertia Sharing page under Files workspace for outgoing links, incoming shares, save-to-library and file requests |
| Workspaces | GET /sharing/workspaces, /workspaces* | Production Inertia Workspaces page under Files workspace for collaborative spaces, members, invitations, delegated files, comments and activity |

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

- Replace stock animated WebGPU landing with simple product entry using existing routes; unused `resources/js/welcome/terrain.*` files and `vgpu`/`@vgpu/wgsl` dependencies were removed on 2026-12-28 (`ROXI-23A.33` npm audit remediation).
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

## Redesign verification and release boundaries

The owner requested a visible, cohesive redesign with an animated public entry. Home now uses an atmospheric CSS background, a clear entry action and three actual capability descriptions. Authentication uses a centered bounded surface, consistent controls and recovery placement. Public headers share brand and appearance placement. Sidebar states use consistent shape and interaction feedback; unavailable transfer status has explicit user-facing wording.

Verification passed frontend lint/type checks, production build, 60 frontend tests, 28 production-asset Chromium combinations and 24 isolated media/sharing combinations. Rendered Persian desktop Home and mobile Login screenshots were inspected. Evidence is in /tmp/roxifile-browser-9T88c4 and /tmp/roxifile-music-evidence-1248633. The media fixture reported its existing bundle-size warning.

Release readiness remains open. Music, Gallery and Sharing require real authorized server integration. Telegram connection creation currently requires server-side CLI authorization. Signed-in production journeys, live upload/download recovery, real OAuth/mail and manual assistive-technology/device validation remain unverified in this redesign pass. Earlier passing layout checks cannot establish whole-product production readiness.

## Persian typography and surface review, 2026-12-06

The review covers every current page component, all six authentication modes, all seven account sections and the existing contextual surfaces listed below. Rendered review uses real production assets on synthetic owner-scoped responses. Home and Login were also opened on the running localhost app. Font evidence uses Chromium CSS.getPlatformFontsForNode so a successful font-family declaration alone cannot pass. Both Regular and Bold faces are supplied locally. No font CDN is used for IRANYekan Web.

| Surface | Review and changes | Runtime evidence |
| --- | --- | --- |
| Home | Balanced Persian title, paragraph wrapping and existing subtle motion | Four locale/theme/viewport configurations and inspected Persian desktop screenshot |
| Login, registration, recovery, reset, verification, expired link | Shared form hierarchy, label spacing and actual Persian font | All six modes in four configurations, original field and token contracts |
| Error | Localized status heading, readable server detail, recovery links | Four configurations |
| Files, recent, favorites, matching content, trash | Compact toolbar with secondary tools in one dropdown, table selection and actions | Catalog browser interactions, menu keyboard dismissal and mobile containment |
| File context actions and dialogs | Action group, new folder, move/copy destination, rename, purge confirmation | Existing catalog regression flow plus mobile/desktop menu screenshots |
| Properties, metadata, versions, preview and offline copies | Readable long values, pending/error feedback and on-demand details | Existing browser flows include rendered PDF, text, DOCX/ODT, image/audio/video, metadata editing, version restore and offline export |
| Search | Flat search controls, advanced filters, condition rules and saved views | Query, pagination, keyboard focus, saved-view actions, error/retry and both Persian panel screenshots |
| Profile, password, sensitive operations, devices, storage, Telegram, advanced | One account section at a time, independent form lifecycle and typography | Seven sections in four configurations |
| Storage quota | Stable LTR amount order and neutral, explicitly styled progress | Actual quota fixture and inspected storage screenshot |
| Administration | Populated account rows and inline editor | Four page configurations plus Persian mobile/desktop editable-form screenshots |
| Sidebar, profile and file tools menus | Consistent spacing, real font, bounded overlays and focus restoration | 13 focused Persian surface captures plus mobile profile regression |
| Upload, download, transfer filters, history and advanced details | Persistent slots, connection selection and separate progress stages | Dedicated synthetic Chromium transfer suite |
| Music, player, queue and track detail | Shared workspace width, headings and Persian font | Isolated media suite with actual generated audio |
| Gallery, albums, viewer and metadata | Shared workspace width, headings and Persian font | Isolated media suite with generated images/video and keyboard viewer flow |
| Sharing, file requests and workspace membership | Shared workspace width, headings and Persian font | Isolated recipient, limits, request, membership and confirmation flows |

The visual review found extra toolbar wrapping on mobile and an orphaned Persian Home title line. Mobile refresh keeps its accessible name while using its icon, and the Home title uses balanced wrapping. Viewport-contained menus are captured after their entrance animations finish. The review also found mixed-direction quota values and native progress colors varying between environments. The amount span now has an explicit text direction and the quota progress has semantic foreground/muted styling.

Production acceptance remains open for signed-in live data, live Telegram authorization and upload/download recovery, production Music/Gallery/Sharing integration, and manual assistive-technology/device testing. The isolated media fixture retains its existing bundle-size advisory.

### Current verification evidence

- Main frontend formatting, lint and type checks passed. The frontend test project typecheck passed. Production assets built successfully after the final authentication input-height refinement.
- Production-asset Chromium suite passed with 72 page/section combinations and 13 Persian menu/panel captures. Evidence: /tmp/roxifile-browser-yQJeGt/ux-audit-production.json and ux-menu-review.json. Both actual custom font rendering and keyboard dismissal/containment were checked.
- Dedicated Chromium transfer suite passed on the same stable production build. It includes localized picker inputs, real browser writable streams, retry/capacity/offline handling, restart, exact download bytes and a Persian-font check. Final screenshot: /tmp/roxifile-transfer-ux07-rtl-mobile-1273308.png.
- Isolated Music/Gallery/Sharing/Workspace browser suite passed with 24 locale/theme/viewport combinations and actual custom-font checks. Evidence: /tmp/roxifile-music-evidence-1273309/ux-audit-design.json. Its existing large-chunk advisory remains.
- Home, Login and Registration were inspected through the running localhost browser. Registration's name, email, password and confirmation inputs now share the same 44-pixel height. Live WOFF2 responses were HTTP 200 and byte-identical to the bundled font assets.

The upload selector labels now use native file inputs behind localized, keyboard-focusable label controls. This keeps file and directory selection behavior while presenting consistent Persian actions. Aggregate and quota progress bars use the same neutral foreground/muted styling.

## Fixed toolbar, quieter loading and transfer panel follow-up

The owner reported selection moving the file panel, crowded text actions, abrupt skeletons, verbose collection descriptions and a noisy transfer footer. The selection row caused the table shift. File action slots are now fixed in one toolbar and the selected count has reserved space in the title row. Text labels appear in focus/hover tips. Common row favorite/download actions use the same compact controls. Search and collection descriptions listed in the feedback were removed.

Initial placeholders use a 180 ms delay and 300 ms minimum display time. They match table rows, search results and quota content. File/search rows and quota data remain mounted during refresh. A failed quota response still clears invalid quota values. CSS movement is scoped to opacity, colors, popovers/dialogs and transfer-panel height, with reduced-motion support.

Header locale and theme selection now use icon menus with actual checked radio items. The transfer footer shows active counts and attention indicators in one 40-pixel summary. Its icon tabs expose detailed views, upload composition opens explicitly and browser-notification consent stays in a settings menu. A root-scroll regression from hidden native file inputs was identified during the animated-panel review. A positioned, clipped panel containing block prevents off-screen input geometry from enlarging the page after collapse.

Browser regressions measure unchanged table position through selection/clearing at 320, 390 and 1280 CSS pixels, toolbar containment at those sizes, keyboard tooltip display, skipped skeletons for fast responses and a minimum visible placeholder duration for a slow response. The existing catalog, account, transfer and isolated media suites use the real menu entry points after the control changes.
