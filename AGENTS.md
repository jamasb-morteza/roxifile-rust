# Laravel for Rust Application

## RoxiFile Rust — mandatory repository rules

- Never create a new Git branch. Never create a Git worktree. Work on the existing branch and existing checkout only; do not switch branches.
- Work only inside this repository. Treat `../roxifile` and its database as read-only references. Preserve unrelated changes; inspect Git status before editing.
- Read [docs/ROADMAP.md](docs/ROADMAP.md), [docs/FEATURE-PARITY.md](docs/FEATURE-PARITY.md) and [docs/REWRITE-PROMPT.md](docs/REWRITE-PROMPT.md) before implementation. Keep stable IDs, checklists, actual test evidence, blockers and commit references current. Separate implementation, validation and release readiness.
- Prefer verified native Laravel Rust APIs, then idiomatic Rust; never invent framework methods. PostgreSQL owns durable state, Redis only cache/coordination; Grammers suitability must be proven. No Authority package.
- Never commit secrets, Telegram session keys or private data. Do not push without explicit authorization. Never claim tests were run if they were not. No destructive tests against ordinary user Telegram accounts or the legacy database.

This is a full-stack Laravel for Rust application with an Inertia + React + TypeScript + Tailwind frontend.

## Project Layout

- `src/app.rs` — Application configuration (`Application::configure()`), migrations, auth, routing, and middleware.
- `src/routes/` — Route definitions (`web.rs`, `api.rs`, `channels.rs`).
- `src/domains/<domain>/` — Folder-first home for owned actions, DTOs, models, HTTP handlers and concrete services.
- `src/http/handlers/` — Application-wide handlers only; domain handlers belong to their owning domain.
- `src/http/middleware/` — Application middleware (including `HandleInertiaRequests`).
- `src/models/` — Stable native model exports; implementations live under domain models/.
- `src/config/` — Application configuration structs.
- `src/console/` — Console commands.
- `src/events/` & `src/listeners/` — Application events and listeners.
- `database/migrations/` — SQL migrations.
- `resources/js/pages/` — Inertia React page components.
- `tests/` — Feature and direct component tests (`#[laravel::test]`).

## Commands

- Run tests: `cargo test` (filter by name, e.g. `cargo test posts`)
- Run app commands: `laravel <command>` (e.g. `laravel route:list`, `laravel list`, `laravel migrate`), or `cargo run -- <command>` if the `laravel` CLI is not installed
- Lint Rust: `cargo clippy --all-targets`
- Format Rust: `cargo fmt`
- Typecheck frontend: `npm run types:check`
- Lint/format frontend: `npm run check` / `npm run check:fix`
- Build frontend assets: `npm run build` (or `npm run build:ssr` for SSR)

## Conventions

- Check the installed framework docs first. Never guess Laravel for Rust APIs from Laravel PHP or other Rust frameworks—use the `writing-laravel-rust-apps` skill to locate and read the exact Markdown docs for the installed `laravel-rust` version.
- **Native migrations standard (`ROXI-NATIVE-03A`):** For all new migrations under `database/migrations/`, use `tx.schema()` first (`create`, `alter`, typed columns, foreign keys, standard indexes, named `check` via `db::raw!`). Drop down to raw `tx.query(...)` only for PostgreSQL-specific constructs that `tx.schema()` cannot express (`WHERE` partial indexes, `GIN`/`pg_trgm`/expression indexes, `plpgsql` functions/triggers, views, extensions, and DML backfills). Always preserve exact PostgreSQL constraint and index names via `.name(...)` when refactoring existing DDL.
- Check sibling files before adding new code and match the application's existing patterns. Be disciplined about creating new folders—organize cleanly by domain, keep a model's factory and policy in the same file as the model, and group small sets of events or listeners together rather than splitting every type into its own file.
- Keep handlers lean and resource-oriented, using standard CRUD actions (`index`, `show`, `create`, `store`, `edit`, `update`, `destroy`). When an operation doesn't fit those verbs, create a focused sub-resource handler module rather than adding custom verb functions to an existing resource.
- Write expressive, direct, idiomatic Rust. Favor clear domain names, short cohesive functions, and shallow structure over layers of indirection (no speculative repositories or abstract wrappers). Use comments sparingly—only for a non-obvious *why*, never to narrate what the code does.
- Keep tests straightforward and focused on app behavior. Write HTTP feature tests (`app.get`, `app.post`, etc.) with subsystem fakes (`queue::fake`, `mail::fake`, etc.), and test jobs, listeners, and scheduled logic directly in their own test files. Verify changes with real tests rather than throwaway scripts, and do not test framework behavior itself.

## Application domains, Actions and DTOs (ROXI-REF)

- Use a domain-first modular monolith. **Mandatory folder-first convention (owner decision 2026-12-06):** every implementation file belongs to its responsibility directory, even if it is the only file of that kind. Use `src/domains/<domain>/actions/<resource>.rs`, `dto/<resource>.rs`, `models/<model>.rs`, `http/handlers/<resource>.rs`, `http/middleware/<name>.rs`, `services/<name>.rs`, and `queries/<name>.sql`. Apply the same convention to jobs, workflows, events, listeners, policies, rules, notifications, mail and console/commands where independently needed. Never create flat `actions.rs`, `dto.rs`, `http.rs` or model/implementation files at the domain root. Domain root `mod.rs` is a module declaration/re-export boundary, not a place for business logic.
- Create a category directory with its first implementation; never pre-create empty folders. Group cohesive related actions by resource, not necessarily one file per function. Keep framework-required model factory and policy declarations alongside their model unless an independently owned policy/factory requires extraction. Existing persisted job/workflow identities and shared framework entry points must not be moved blindly. Keep deliberate framework/type facades; the obsolete support namespace has been retired.
- Run `bash scripts/check-domain-layout.sh` (also enforced in CI) before closing every domain change. Use canonical owning-domain imports; no support namespace or direct adapter business SQL. The readiness SELECT 1 probe is the only explicit exception. Do not create global action/DTO directories for new work.
- Current owners: identity, catalog, storage, transfers, telegram, networking, discovery. Future: sharing (includes workspaces), protection (includes device keys), media. Do not pre-create empty modules; authorization stays with owning resource policies and identity account roles. Administration/notifications are composition/native mechanisms unless an independent lifecycle emerges. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).
- Keep central bootstrap, route composition, shared middleware, migrations, frontend and test entry points. Native framework model/policy/factory and attribute-based registration remain intact. Do not rename serialized job/workflow types or durable identifiers without compatibility verification; keep temporary reexports where required.
- Thin HTTP/CLI/jobs/workflows call application actions. Use concrete async snake_case functions, normalized typed DTOs where useful and direct typed arguments for simple operations. No generic BaseAction/dispatcher, speculative repository traits, CQRS or boilerplate wrappers. HTTP response rendering and protocol parsing remain in adapters; no new direct SQL in handlers/CLI.
- Require trusted actors/capabilities and resource authorization regardless of entry point; never accept owner IDs from a request as proof. Preserve native current-password checks, OAuth state and provider subject proof. Sensitive DTOs are not logged or serialized.
- Preserve API contracts, transactions, owner locks, revisions, fencing, durable offsets, retry and workflow idempotency, provider/streaming boundaries and feature flags. Do not split atomic cross-domain operations merely to remove an import; document and gradually reduce actual coupling. No placeholder actions for future features.
- Maintain [docs/ACTION-INVENTORY.md](docs/ACTION-INVENTORY.md) and ROXI-REF evidence in [docs/ROADMAP.md](docs/ROADMAP.md); run scoped regression tests before checking off a stage.

## Product UX and design system

- Current delivery order (owner decision 2026-12-06): finish the shared UI/UX baseline and existing-screen redesign before resuming structural ROXI-REF domain migration. Preserve prior moves, current backend contracts and all unrelated changes; make only narrowly necessary compatibility/security fixes during UI work. Design fixtures must not appear as functional production features. See ROXI-UX execution order in ROADMAP.
- Follow [docs/PRODUCT-UX.md](docs/PRODUCT-UX.md) and ROXI-UX. Files, Music and Gallery share one shadcn rust-react / UI SDK design system and application shell. Keep interfaces compact, neutral, accessible and fully responsive with FA/EN and RTL/LTR.
- Prefer feature-local components and native Inertia/React state, semantic tokens and existing UI primitives. Keep queue/visualizer and gallery metadata panels on demand; never duplicate storage or transfer engines. Do not add dead menu items, competing component libraries, or decorative complexity. Keep persistent player and transfer UI from covering content.
- Starter kit adoption is incremental; inspect changes, preserve existing functionality and verify tests, typecheck, build and browser interaction before closing a UX task.

## Skills

Load the relevant skill under `.agents/skills/` when working on these areas:

- `upgrading-laravel-rust` — Upgrading Laravel Rust, applying release migrations, and verifying the application.
- `writing-laravel-rust-apps` — Locating version-matched framework docs, application structure, resource handlers, action functions, and Rust style.
- `database-and-models` — Models, typed queries, relationships, forward-only migrations, schema builder, and factories.
- `validation-and-input` — Typed request bodies (`Valid<T>`), query structs (`Query<T>`), authorization hooks, and custom rules.
- `auth-and-authorization` — Session/request authentication, auth pages, `#[policy]` structs, and permission checks.
- `queues-and-workflows` — Queued jobs, durable workflows, events, listeners, and scheduled tasks.
- `testing-laravel-rust-apps` — Writing feature tests, database/factory/seeder setup, faking subsystems, and testing jobs and scheduled code directly.
- `inertia-frontend` — Building Inertia v3 + React + TypeScript pages, forms, shared props, and Vite Plus assets.
