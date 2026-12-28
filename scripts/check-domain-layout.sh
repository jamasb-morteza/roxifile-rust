#!/usr/bin/env bash
# Folder-first domain boundaries; keep application adapters free of business SQL.
set -euo pipefail
cd "$(dirname "$0")/.."
python3 - <<'CHECK'
from pathlib import Path
import re
import sys

root = Path("src/domains")
errors = []
categories = set("actions dto models http services queries jobs workflows events listeners policies rules notifications mail console".split())
http_categories = set("handlers middleware requests responses resources".split())

def fail(path, reason):
    errors.append(f"{path}: {reason}")

def boundary(path):
    if not (path / "mod.rs").is_file():
        fail(path, "missing mod.rs")
    for child in path.iterdir():
        if child.is_file() and child.name != "mod.rs":
            fail(child, "implementation belongs in a responsibility directory")

boundary(root)
for domain in sorted(root.iterdir()):
    if not domain.is_dir():
        continue
    boundary(domain)
    for category in domain.iterdir():
        if category.is_dir():
            if category.name not in categories:
                fail(category, "unknown responsibility directory; update architecture contract explicitly")
            if category.name != "queries" and not (category / "mod.rs").is_file():
                fail(category, "missing category mod.rs")
            if not any(p.is_file() and p.name != "mod.rs" for p in category.rglob("*")):
                fail(category, "empty responsibility directory")
    mod = domain / "mod.rs"
    if mod.is_file() and re.search(r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:fn|struct|enum|trait|impl|static|const)\s", mod.read_text()):
        fail(mod, "domain root is a declaration/reexport boundary, not implementation")
    http = domain / "http"
    if http.is_dir():
        boundary(http)
        for child in http.iterdir():
            if child.is_dir():
                if child.name not in http_categories:
                    fail(child, "use a named HTTP responsibility directory")
                if not (child / "mod.rs").is_file():
                    fail(child, "missing HTTP category mod.rs")

# Only the application readiness adapter may query a dependency directly.
# It must remain a SELECT 1 probe, never application persistence.
sql = re.compile(r"\bdb\s*::\s*(?:query\s*!|transaction\s*\()")
adapters = list(Path("src/http").rglob("*.rs")) + list(Path("src/console").rglob("*.rs"))
for domain in root.iterdir():
    if domain.is_dir():
        for category in ("http", "console", "jobs", "workflows"):
            adapters += list((domain / category).rglob("*.rs"))
for path in adapters:
    source = path.read_text()
    if path == Path("src/http/handlers/readiness.rs"):
        source = source.replace('db::query!("SELECT 1")', "")
    if sql.search(source):
        fail(path, "direct SQL/transaction in adapter; call an owning-domain action")

legacy = re.compile(r"\bsupport\s*::\s*(?:catalog|search|telegram|transfers|\{)")
for path in [*Path("src").rglob("*.rs"), *Path("tests").rglob("*.rs")]:
    if legacy.search(path.read_text()):
        fail(path, "obsolete support namespace; use domains::<owner>")
if Path("src/support").exists():
    fail(Path("src/support"), "retired compatibility namespace must not return")

core_dir = Path("crates/roxifile-core")
forbidden_core = re.compile(r"\b(?:laravel(?:[-_]rust)?|tokio[-_]postgres|redis|axum|grammers)\b")
core_manifest = core_dir / "Cargo.toml"
if core_manifest.is_file() and forbidden_core.search(core_manifest.read_text()):
    fail(core_manifest, "roxifile-core must stay framework- and provider-independent")
for path in (core_dir / "src").rglob("*.rs"):
    if forbidden_core.search(path.read_text()):
        fail(path, "roxifile-core must not import framework, database, cache, HTTP, or Telegram crates")

if errors:
    print("\n".join(errors), file=sys.stderr)
    sys.exit(1)
print("Domain layout, module boundaries, adapter SQL and canonical imports OK")
CHECK
