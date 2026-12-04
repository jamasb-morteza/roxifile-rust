# Stream C — PostgreSQL file discovery

**Status (2026-12-04):** implementation candidate; PostgreSQL isolated integration and TypeScript checks passed. Not released. No shared database migration, commit, push, branch, worktree or cache cleanup was performed by Stream C.

## Scope and parity

- ROXI-12B — saved searches and dynamic smart folders; legacy ORG-05 / LEG-0153, LEG-0268, LEG-0342.
- ROXI-12C — owner-scoped file/directory search and filtering; LEG-0269. Tag and music search remain separate, unfinished dependencies (ROXI-12A and Phase 16).
- Legacy reference inspected read-only: `app/Domains/Files/Actions/SearchFiles.php`, `ManageSavedFileSearches.php`, `Data/SavedFileSearchData.php`. Legacy smart folders return files, with no server-side protected metadata; Rust preserves that boundary. Legacy relative-date operators, tag conditions, folder-path text matching and relevance ranking are not yet parity-complete.

## Design

Search is a live PostgreSQL query, not an external index or queue. Logical `files` own display names, custom metadata, favorite and folder placement; `storage_objects` own immutable original name, MIME, size and independently verified transport facts. Multiple logical entries can reference one object without inheriting or sharing metadata. `description` is a conventional string key within existing entry-level `custom_metadata`, not an object-level column.

`src/support/search/query.sql` is the production SQL source. The Laravel Rust PostgreSQL connection binds all seven parameters; no caller input is interpolated as SQL. Search modes and sorts are allowlisted. One SQL statement provides a coherent MVCC snapshot for candidate search, owner, verification, ancestor visibility, filters, sort and pagination. All file candidates are joined through owner-qualified storage, transfer, Telegram binding and session relationships; completed transfer evidence must agree with the object; deletion-intent objects are excluded. Recursive directory visibility starts only at active owner roots, walks at most 64 levels, and excludes entries whose parent is hidden, including when searching trash. Individually trashed entries with visible parents remain searchable only in the trash view. Folder/subtree filters use owner-visible IDs; missing/foreign IDs cannot broaden a query.

Explicit modes: contains (escaped literal LIKE on display/original name and metadata JSON text), exact, prefix, fuzzy (pg_trgm fixed threshold 0.3), fulltext (simple dictionary on names and entry metadata, no external stemming/model). Normalization folds case, Arabic yeh/kaf to Persian, both digit sets to ASCII, removes ZWNJ/tatweel. Metadata equality uses JSONB containment; description contains searches the actual string. Display-name extension, MIME, byte ranges, UTC epoch date ranges, provider, connection, folder/subtree, favorites, and active/trashed filters compose with AND. Current provider is Telegram; encryption filter only accepts the actual catalog contract `not_managed`. Unknown/unsupported fields and modes return 422 instead of silently widening results.

Sorting is deterministic by selected key (name under C collation, created/updated at microsecond precision, size, or ID) plus entry kind and ID. Results are limited to 51 rows to return 50 and a next cursor. Cursor binds the serialized definition digest, owner and full order tuple. It is not an authorization credential or a signed snapshot; mutable sort keys can move an entry between separate requests. Browser cancellation suppresses obsolete responses; DB work is bounded by transaction-local 3-second statement timeout. PostgreSQL custom planning is selected per search transaction to avoid generic filter plans; no session-wide configuration changes.

## Schema/indexes

Additive migrations, allocated under the shared lock:
- `2026_12_04_150001_create_file_discovery.rs`: immutable normalization; trigram GIN for display names, directories and storage original names; JSONB path GIN for entry metadata; simple text vector GIN; owner/update B-trees; owner-scoped saved definitions with unique owner/kind/name.
- `2026_12_04_150004_extend_discovery_conditions.rs`: metadata text trigram, original-name and directory fulltext GIN, bounded JSON rule evaluator. Depends on Agent A's catalog custom metadata and favorite migrations.
- Existing `2026_12_03_180000_enable_pg_trgm.rs` supplies the extension; no new search service/extension. Existing owner/parent, owner/active, object-owner, binding and deletion indexes remain in place. No global unique names and no deduplicated entry-level metadata.

Candidate matching on files and original names is split before verified-object joining, allowing separate PostgreSQL indexes. GIN maintenance is a real operational consideration: freshly inserted pending lists can lead to sequential plans. The current B-trees help owner and update access, but broad ordering and recursive subtree work are not claimed to be index-only; top-N sorting may still process many matches inside PostgreSQL. All rows are bounded at the application boundary.

## HTTP contracts

All routes use the stateful authenticated web group. JSON responses use private/no-store caching. IDs and byte counts in result rows are decimal strings.

| Method | Path | Contract |
|---|---|---|
| GET | /search | Independent Inertia page Search/Index |
| GET | /search/results | URL-encoded `spec` JSON definition; optional opaque `cursor`; returns `{data,next_cursor}` |
| GET | /search/saved | Owner-only list, up to 100 definitions |
| POST | /search/saved | CSRF-protected JSON `{name,kind,definition}`; definition is a JSON string |
| PATCH | /search/saved/{id} | Same payload; owner-only update |
| DELETE | /search/saved/{id} | CSRF-protected owner-only delete |
| GET | /search/saved/{id}/results | Execute current saved definition; optional cursor; spec override rejected |

Example spec: `{"version":1,"q":"گزارش","mode":"contains","kind":"file","favorite":true,"sort":"updated","direction":"desc","min_size":1024}`.

Definitions are version 1 (omitted version resolves to 1); max serialized size 4096 bytes; unknown fields forbidden. `conditions` supports AND/OR groups with text, exact metadata and numeric/date-range leaves. Max nesting depth 4, max 32 nodes, max 8 children per group, allowlisted fields and match modes, bounded leaf strings. No raw SQL accepted or persisted. Smart folders force file-only dynamic results; explicit directory-only smart folder is rejected. Stored definitions contain no cursors, results or permission grants. Saved names are unique per owner/kind and writes serialize on the owner lock, with a 100-view cap. Directory and connection references are validated on save; missing references during execution fail closed. Shared search definitions are intentionally not implemented.

## UI/integration

`resources/js/pages/Search/Index.tsx` owns the independent UI, `resources/js/components/search/ConditionEditor.tsx` owns its reusable nested filter builder. 300 ms debounce, AbortController, loading/empty/error states, previous/next cursor navigation, bilingual labels, RTL, saved view create/edit/delete/open and arrow/Escape keyboard navigation. Direct result links navigate to the corresponding file-manager parent or active folder. Agent A owns `Files/Index.tsx`; integration is a minimal Inertia link to `/search` (and optionally a future focus-by-kind/id contract to highlight a specific result). Stream C has not independently edited Agent A's main page.

Future tags must use owner-qualified logical entry assignments and validate stored tag IDs; missing tags must not broaden negative queries. Future sharing must apply effective authorization *before* pagination and must not treat a saved view as a grant. Before any protected encryption modes are added, exclude protected names/metadata from server-side indexing, search, logs and results by explicit schema/access design; do not reuse plaintext index expressions on sensitive decrypted fields. Keep request query strings out of proxy/access logs (they can contain private ordinary metadata). No encrypted catalog or external embedding functionality was introduced.

## Actual validation and query plans

Commands (under the same shared repository lock):
```bash
LOCK="$(git rev-parse --absolute-git-dir)/roxifile-parallel.lock"
flock -x "$LOCK" npm run types:check
flock -x "$LOCK" scripts/qa-search-local.sh
```

The latter launches an isolated temporary PostgreSQL cluster using a private Unix socket, validates the socket/database before applying migrations, uses synthetic fixtures, runs only `cargo test --locked --offline --test search_discovery -- --ignored --nocapture --test-threads=1`, then stops and deletes only its private cluster. No Telegram requests, no shared DB migration. Fixture data covers two owners, verified files, nested directories, Arabic/Persian normalization, prefix/original-name/FTS/fuzzy, literal wildcards and SQL injection, metadata filters, favorite, nested rules, hidden ancestors including trash, file rename/metadata/trash/restore, logical copy and move, permanent deletion, 101 stable name-ordered entries across three cursor pages, and saved CRUD/execution/owner isolation. Mutations use synthetic SQL fixtures, not a live provider upload. Browser rendering/keyboard interaction still needs real-browser QA. Final extended repeat also tested anonymous 401, foreign connection, provider/encryption and exact UTC date windows, invalid encryption mode, mismatched-definition and cross-owner cursor rejection, and foreign saved-view update rejection; **1 passed / 0 failed** in 2.24 s, launcher 5.72 s, exit 0. Repeat file plan execution was 2.350 ms, direct directory LIKE was 0.994 ms (warm synthetic fixture; prior full plan table retained).

Measured successful run: targeted Rust integration **1 passed / 0 failed** (2.69 s test execution), frontend `npm run types:check` **exit 0**. Initial shared compile hit an Agent B in-progress `User.is_admin` mismatch; Agent B's later changes resolved it without edits from Stream C. Early private harness failures (refresh-database role lacked CREATEDB, private socket settings inspection) were fixed by explicit private cluster migration and granting only the test role pg_read_all_settings within the disposable cluster.

Planner evidence (10,105 owner-visible/synthetic directory rows approximately; 5,000 synthetic logical copies sharing one object, plus fixture files, after VACUUM ANALYZE; shared buffers warm; one representative selective hit in each case):

| Query | Plan evidence | Planning ms | Execution ms | Shared buffer hits |
|---|---|---:|---:|---:|
| Initial direct directory LIKE before vacuum | Seq Scan, 10,104 rows removed | 0.288 | 82.300 | 144 |
| Direct directory LIKE after vacuum | Bitmap Index Scan directories_discovery_name_trgm | 0.352 | 1.674 | 112 |
| Actual end-to-end directory query | Bitmap Index Scan directories_discovery_name_trgm; recursive CTE not executed for root result | 7.307 | 2.583 | 112 |
| Actual end-to-end file query | BitmapOr files_discovery_name_trgm + files_discovery_metadata_text_trgm, object-owner and transfer indexes | 8.462 | 3.777 | 205 |

All measured plans came from EXPLAIN (ANALYZE, BUFFERS), without disabling sequential scans. Test prints full plans for the actual SQL source, not a substituted simplified endpoint. The original-name branch had only two storage objects, so the planner did not need its trigram index in this fixture. The file query still scanned 5,002 copies for the single verified object and discarded 5,000 candidates; mixed providers/distinct objects, deep subtree, concurrent write load, GIN pending-list behavior and large-library latency require additional production-like QA. These are execution/planning measurements, not claimed end-user HTTP latency or generalized speedups.

## Remaining work / release gates

- ROXI-12A tags/folder tags and favorites on any future non-file entity: coordinate real schema first. No insecure fake tag filters.
- ROXI-12C.06 tag queries and .07 music search; legacy path search, relevance ranking, relative-date conditions and tag-specific NOT/AND/OR are not done.
- Full browser testing (debounce race, keyboard, mobile, RTL, saved editor), accessibility, navigation hook in Agent A main page, file focus/direct actions.
- Additional query plans for deep subtrees, multi-owner/multi-object data, broad queries, FTS and metadata equality; independent security/load review. Do not mark release ready.
- Apply additive migrations to shared DB only after coordinated approval. Preserve existing checkout and other agents' changes.
