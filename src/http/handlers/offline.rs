use crate::models::User;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::Value;
use std::collections::{HashSet, VecDeque};

const OFFLINE_SHELL_JSON: &str =
    r#"{"component":"Offline/Index","props":{"offline_shell":true},"url":"/offline","version":""}"#;

const APP_ENTRY_KEY: &str = "resources/js/app.tsx";
const OFFLINE_PAGE_KEY: &str = "resources/js/pages/Offline/Index.tsx";

fn is_safe_asset_path(raw: &str) -> bool {
    raw.starts_with("assets/")
        && !raw.contains("..")
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'_' | b'-'))
}

fn push_unique(list: &mut Vec<String>, value: &str) {
    if !list.iter().any(|existing| existing == value) {
        list.push(value.to_owned());
    }
}

fn collect_manifest_shell_assets(manifest: &Value) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut entry_scripts = Vec::new();
    let mut modulepreloads = Vec::new();
    let mut styles = Vec::new();
    let mut visited = HashSet::new();
    let mut queue = VecDeque::from([APP_ENTRY_KEY.to_owned(), OFFLINE_PAGE_KEY.to_owned()]);

    while let Some(key) = queue.pop_front() {
        if !visited.insert(key.clone()) {
            continue;
        }
        let Some(entry) = manifest.get(&key) else {
            continue;
        };
        if let Some(file) = entry.get("file").and_then(Value::as_str)
            && is_safe_asset_path(file)
        {
            if key == APP_ENTRY_KEY {
                push_unique(&mut entry_scripts, file);
            } else {
                push_unique(&mut modulepreloads, file);
            }
        }
        if let Some(css_list) = entry.get("css").and_then(Value::as_array) {
            for item in css_list {
                if let Some(css) = item.as_str()
                    && is_safe_asset_path(css)
                {
                    push_unique(&mut styles, css);
                }
            }
        }
        if let Some(imports) = entry.get("imports").and_then(Value::as_array) {
            for item in imports {
                if let Some(import_key) = item.as_str()
                    && !visited.contains(import_key)
                {
                    queue.push_back(import_key.to_owned());
                }
            }
        }
    }

    (entry_scripts, modulepreloads, styles)
}

fn manifest_shell_assets() -> (Vec<String>, Vec<String>, Vec<String>) {
    let Ok(text) = std::fs::read_to_string("public/build/manifest.json") else {
        return (Vec::new(), Vec::new(), Vec::new());
    };
    let Ok(manifest) = serde_json::from_str::<Value>(&text) else {
        return (Vec::new(), Vec::new(), Vec::new());
    };
    collect_manifest_shell_assets(&manifest)
}

pub async fn show(user: Authenticated<User>) -> laravel::Result<Page> {
    let owner = crate::domains::catalog::owner(&user)?;
    Ok(inertia::render(
        "Offline/Index",
        props! {
            offline_owner => owner.to_string(),
        },
    ))
}

pub async fn shell() -> laravel::Result<Response> {
    let (entry_scripts, modulepreloads, styles) = manifest_shell_assets();
    let mut head = String::from(
        r##"<meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>RoxiFile — Offline</title><link rel="icon" type="image/png" sizes="32x32" href="/favicon-32x32.png"><link rel="icon" href="/favicon.ico" sizes="any"><link rel="apple-touch-icon" href="/apple-touch-icon.png"><link rel="manifest" href="/manifest.webmanifest"><meta name="theme-color" content="#0f172a">"##,
    );
    for css in &styles {
        head.push_str(&format!(r#"<link rel="stylesheet" href="/build/{css}">"#));
    }
    for chunk in &modulepreloads {
        head.push_str(&format!(r#"<link rel="modulepreload" href="/build/{chunk}">"#));
    }
    for js in &entry_scripts {
        head.push_str(&format!(r#"<script type="module" src="/build/{js}"></script>"#));
    }
    let html = format!(
        r#"<!DOCTYPE html><html lang="fa" dir="rtl"><head>{head}</head><body class="antialiased"><script data-page="app" type="application/json">{OFFLINE_SHELL_JSON}</script><div id="app"></div></body></html>"#
    );

    Ok(Response::new(html)
        .with_status(StatusCode::OK)
        .with_header("Content-Type", "text/html; charset=utf-8")
        .with_header("Cache-Control", "public, max-age=60, must-revalidate")
        .with_header("X-Content-Type-Options", "nosniff"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn collects_transitive_imports_styles_handles_cycles_and_filters_unsafe_paths() {
        let manifest = json!({
            "resources/js/app.tsx": {
                "file": "assets/app-123.js",
                "css": ["assets/app-123.css", "assets/../evil.css"],
                "imports": ["_shared.js"],
                "dynamicImports": ["resources/js/pages/Admin/Dashboard.tsx"]
            },
            "resources/js/pages/Offline/Index.tsx": {
                "file": "assets/offline-456.js",
                "css": ["assets/offline-456.css"],
                "imports": ["_shared.js", "_nested.js"]
            },
            "_shared.js": {
                "file": "assets/shared-789.js",
                "css": ["assets/shared-789.css", "assets/app-123.css"],
                "imports": ["resources/js/app.tsx", "_nested.js"]
            },
            "_nested.js": {
                "file": "assets/nested-000.js",
                "imports": ["_shared.js"]
            },
            "resources/js/pages/Admin/Dashboard.tsx": {
                "file": "assets/admin-999.js"
            },
            "_unsafe.js": {
                "file": "other/bad.js"
            }
        });

        let (entry_scripts, modulepreloads, styles) = collect_manifest_shell_assets(&manifest);

        assert_eq!(entry_scripts, vec!["assets/app-123.js"]);
        assert_eq!(
            modulepreloads,
            vec!["assets/offline-456.js", "assets/shared-789.js", "assets/nested-000.js"]
        );
        assert_eq!(
            styles,
            vec!["assets/app-123.css", "assets/offline-456.css", "assets/shared-789.css"]
        );
    }
}
