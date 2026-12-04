# File Manager interaction (ROXI-10A.14–19)

The existing React/Inertia catalog page uses the authenticated directory,
verified-file, bulk mutation, purge and cache APIs. No schema, provider or
Rust dependency changes were needed for this increment.

## Interaction

- Breadcrumb and parent navigation, click a folder name or double-click its
  row, per-folder Trash, separate cursor pagination for files and folders.
- Row click, checkbox, Ctrl/Command click and Shift range selection in visual
  order. Typed file/directory keys preserve decimal BIGINT IDs even when the
  same numeric ID exists in both tables. Select loaded is capped at 100;
  loading more preserves selection, navigation/refresh resets it.
- Selection toolbar, right-click and keyboard context menu, touch-accessible
  action button. Single rename, move/copy, trash/restore, explicit permanent
  deletion. Move/copy use a paginated active-folder picker instead of entering
  raw IDs. A single file copy preserves the optional independent display name.
  Multi-item operations use the existing atomic bulk endpoint.
- Internal drag/drop onto a visible folder or breadcrumb: move only, explicit
  confirmation before mutation, selected/self and same-parent drops rejected.
  The server remains authoritative for cycle/depth/ownership and name conflicts.
  External file drops are not uploads; no dataTransfer payload is trusted as
  a catalog ID. Touch users can use the selection toolbar and picker.
- Native modal dialogs, Escape/cancel, in-flight mutation guard, localized
  conflict/session/availability errors, no automatic retry of mutations.
  Purge requires typing PERMANENTLY_DELETE; the receipt distinguishes deleted
  catalog entries from pending provider deletion. Trash includes expandable
  owner-scoped read-only deletion-request history and manual refresh.
- Download preparation, polling and cache controls retained. English/Persian
  UI switch persisted locally, RTL layout, dark theme classes and responsive
  horizontally scrollable table. Folder Trash remains per parent.

Keyboard shortcuts: Ctrl/Command+A selects up to 100 loaded entries, Shift+click
selects a range, arrows move row focus/selection, Shift+arrows extend range,
Space toggles the focused row, Enter opens a selected folder, Alt+Up goes to the
parent, F2 renames, Delete opens the active-item Trash confirmation, Shift+Delete
in Trash opens the typed permanent-deletion confirmation, Escape clears or
closes. ContextMenu or Shift+F10 opens row actions. Input controls and open
modals do not run the global selection shortcuts.

## Local validation

2026-12-04: TypeScript app and frontend test configurations passed; seven
frontend unit tests (four selection/drop tests plus three existing byte tests)
passed. Targeted type-aware Vite Plus lint: zero warnings/errors. Production
build passed. One Chromium production-asset smoke run passed using an isolated
loopback mock Inertia/API server and disposable profile, including typed IDs,
multi-selection, mixed and named copy, destination exclusion, context menu,
409 conflict recovery, external-drop rejection, internal drag/drop confirmation,
folder navigation, F2 rename, download preparation, restore, typed purge
confirmation, deletion-status view, Persian RTL and 390px viewport containment.
The browser test dispatches controlled DOM events rather than physical pointer
gestures. No production user, real database, real Telegram operation or external
network is used by this browser fixture.

Run:
```bash
npm run types:check
npm run test:frontend
npm run build
npm run test:browser
```

The browser smoke test requires locally installed Chromium and Node WebSocket.
It prints the path to its synthetic mobile RTL screenshot and removes its
disposable browser profile. Real authenticated application end-to-end testing,
cross-browser/touch and physical drag gesture QA, manual visual review across
themes, TUS browser upload and live remote download remain release gates.
No full application regression or global trash implementation is claimed.
