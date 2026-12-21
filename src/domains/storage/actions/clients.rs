use std::fs::File as StdFile;
use std::io::Read;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use url::Url;

use crate::config::ClientDownloads;
use crate::domains::storage::dto::clients::{
    ClientArtifactVariant, ClientDownloadsCatalog, ClientPlatform, ClientPlatformCatalog,
};

struct ArtifactSpec {
    arch: &'static str,
    aliases: &'static [&'static str],
    candidates: &'static [&'static str],
    external_filename: &'static str,
}

const LINUX_SPECS: [ArtifactSpec; 2] = [
    ArtifactSpec {
        arch: "x86_64",
        aliases: &["x86_64", "amd64"],
        candidates: &[
            "roxifile-mesh-agent-linux-x86_64.tar.gz",
            "roxifile-mesh-agent-linux-x86_64",
        ],
        external_filename: "roxifile-mesh-agent-linux-x86_64.tar.gz",
    },
    ArtifactSpec {
        arch: "aarch64",
        aliases: &["aarch64", "arm64"],
        candidates: &[
            "roxifile-mesh-agent-linux-aarch64.tar.gz",
            "roxifile-mesh-agent-linux-aarch64",
        ],
        external_filename: "roxifile-mesh-agent-linux-aarch64.tar.gz",
    },
];

const MACOS_SPECS: [ArtifactSpec; 2] = [
    ArtifactSpec {
        arch: "arm64",
        aliases: &["arm64", "aarch64"],
        candidates: &[
            "roxifile-mesh-agent-macos-arm64.tar.gz",
            "roxifile-mesh-agent-macos-arm64",
        ],
        external_filename: "roxifile-mesh-agent-macos-arm64.tar.gz",
    },
    ArtifactSpec {
        arch: "x86_64",
        aliases: &["x86_64", "amd64"],
        candidates: &[
            "roxifile-mesh-agent-macos-x86_64.tar.gz",
            "roxifile-mesh-agent-macos-x86_64",
        ],
        external_filename: "roxifile-mesh-agent-macos-x86_64.tar.gz",
    },
];

const WINDOWS_SPECS: [ArtifactSpec; 1] = [ArtifactSpec {
    arch: "x86_64",
    aliases: &["x86_64", "amd64"],
    candidates: &[
        "roxifile-mesh-agent-windows-x86_64.zip",
        "roxifile-mesh-agent-windows-x86_64.exe",
    ],
    external_filename: "roxifile-mesh-agent-windows-x86_64.zip",
}];

const ANDROID_SPECS: [ArtifactSpec; 2] = [
    ArtifactSpec {
        arch: "arm64-v8a",
        aliases: &["arm64-v8a", "arm64", "aarch64"],
        candidates: &[
            "roxifile-android-arm64-v8a.apk",
            "app-arm64-v8a-release.apk",
            "app-arm64-v8a-debug.apk",
        ],
        external_filename: "app-arm64-v8a-release.apk",
    },
    ArtifactSpec {
        arch: "armeabi-v7a",
        aliases: &["armeabi-v7a", "armv7", "arm"],
        candidates: &[
            "roxifile-android-armeabi-v7a.apk",
            "app-armeabi-v7a-release.apk",
            "app-armeabi-v7a-debug.apk",
        ],
        external_filename: "app-armeabi-v7a-release.apk",
    },
];

pub enum ResolvedClientArtifact {
    Local {
        path: PathBuf,
        filename: String,
        size_bytes: u64,
        sha256: Option<String>,
    },
    ExternalRedirect {
        download_url: String,
        sha256_url: String,
        filename: String,
    },
    Unavailable {
        expected_filename: Option<String>,
    },
}

fn specs_for(platform: ClientPlatform) -> &'static [ArtifactSpec] {
    match platform.download_platform() {
        ClientPlatform::Linux | ClientPlatform::Nas => &LINUX_SPECS,
        ClientPlatform::Macos => &MACOS_SPECS,
        ClientPlatform::Windows => &WINDOWS_SPECS,
        ClientPlatform::Android => &ANDROID_SPECS,
        ClientPlatform::Ios => &[],
    }
}

fn select_spec(platform: ClientPlatform, arch: Option<&str>) -> Option<&'static ArtifactSpec> {
    let specs = specs_for(platform);
    if specs.is_empty() {
        return None;
    }
    let Some(raw) = arch.map(str::trim).filter(|s| !s.is_empty()) else {
        return specs.first();
    };
    let lower = raw.to_ascii_lowercase();
    specs
        .iter()
        .find(|spec| spec.aliases.iter().any(|alias| *alias == lower))
}

pub fn sanitize_public_origin(raw: &str, require_https: bool) -> Option<String> {
    let parsed = Url::parse(raw.trim()).ok()?;
    let scheme = parsed.scheme();
    if scheme != "https" && (require_https || scheme != "http") {
        return None;
    }
    if !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || !(parsed.path().is_empty() || parsed.path() == "/")
    {
        return None;
    }
    let host = parsed.host_str()?;
    let authority = match parsed.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    };
    if authority.is_empty()
        || !authority
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b':' | b'-'))
    {
        return None;
    }
    Some(format!("{scheme}://{authority}"))
}

pub fn sanitize_release_base_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    if trimmed
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '\'' | '"' | '`' | '$' | ';' | '\\' | '|' | '&'))
    {
        return None;
    }
    let parsed = Url::parse(trimmed).ok()?;
    if parsed.scheme() != "https"
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return None;
    }
    Some(trimmed.to_owned())
}

pub fn resolve_public_origin(request_origin: &str) -> laravel::Result<String> {
    let config = laravel::config();
    let app_url = config.app.url.as_str();
    let is_dev = matches!(config.app.env.as_str(), "local" | "testing");
    let resolved = if is_dev {
        sanitize_public_origin(request_origin, false).or_else(|| sanitize_public_origin(app_url, false))
    } else {
        sanitize_public_origin(app_url, true).or_else(|| sanitize_public_origin(request_origin, true))
    };
    resolved.ok_or_else(|| laravel::abort_with(400, "Invalid server origin."))
}

fn current_config() -> ClientDownloads {
    laravel::config()
        .get::<ClientDownloads>()
        .cloned()
        .unwrap_or(ClientDownloads {
            artifacts_dir: "storage/app/clients".to_owned(),
            release_base_url: String::new(),
        })
}

fn valid_sha256_token(raw: &str) -> Option<String> {
    let token = raw.split_whitespace().next()?;
    if token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(token.to_ascii_lowercase())
    } else {
        None
    }
}

fn read_or_compute_sha256(dir: &Path, filename: &str, path: &Path) -> Option<String> {
    let sidecar = dir.join(format!("{filename}.sha256"));
    if let Ok(canonical_dir) = dir.canonicalize()
        && let Ok(canonical_sidecar) = sidecar.canonicalize()
        && canonical_sidecar.starts_with(&canonical_dir)
        && let Ok(contents) = std::fs::read_to_string(&canonical_sidecar)
        && let Some(hash) = valid_sha256_token(&contents)
    {
        return Some(hash);
    }
    let mut file = StdFile::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{byte:02x}");
    }
    Some(hex)
}

fn resolve_spec_artifact(cfg: &ClientDownloads, spec: &ArtifactSpec) -> ResolvedClientArtifact {
    let dir = Path::new(cfg.artifacts_dir.trim());
    if !cfg.artifacts_dir.trim().is_empty()
        && let Ok(canonical_dir) = dir.canonicalize()
    {
        for candidate in spec.candidates {
            let candidate_path = dir.join(candidate);
            if let Ok(canonical_file) = candidate_path.canonicalize()
                && canonical_file.starts_with(&canonical_dir)
                && let Ok(meta) = canonical_file.metadata()
                && meta.is_file()
            {
                let sha256 = read_or_compute_sha256(&canonical_dir, candidate, &canonical_file);
                return ResolvedClientArtifact::Local {
                    path: canonical_file,
                    filename: (*candidate).to_owned(),
                    size_bytes: meta.len(),
                    sha256,
                };
            }
        }
    }
    if let Some(base) = sanitize_release_base_url(&cfg.release_base_url) {
        let download_url = format!("{base}/{}", spec.external_filename);
        let sha256_url = format!("{download_url}.sha256");
        return ResolvedClientArtifact::ExternalRedirect {
            download_url,
            sha256_url,
            filename: spec.external_filename.to_owned(),
        };
    }
    ResolvedClientArtifact::Unavailable {
        expected_filename: Some(spec.external_filename.to_owned()),
    }
}

pub fn resolve_client_artifact_in(
    cfg: &ClientDownloads,
    platform: ClientPlatform,
    arch: Option<&str>,
) -> ResolvedClientArtifact {
    let Some(spec) = select_spec(platform, arch) else {
        return ResolvedClientArtifact::Unavailable {
            expected_filename: None,
        };
    };
    resolve_spec_artifact(cfg, spec)
}

pub fn resolve_client_artifact(platform: ClientPlatform, arch: Option<&str>) -> ResolvedClientArtifact {
    let cfg = current_config();
    resolve_client_artifact_in(&cfg, platform, arch)
}

pub fn build_client_catalog_in(cfg: &ClientDownloads, origin: &str) -> ClientDownloadsCatalog {
    let platforms = ClientPlatform::ALL
        .into_iter()
        .map(|platform| {
            let slug = platform.slug();
            let dl_slug = platform.download_platform().slug();
            let specs = specs_for(platform);
            let variants: Vec<ClientArtifactVariant> = specs
                .iter()
                .map(|spec| {
                    let dl_url = format!("{origin}/clients/{dl_slug}/download?arch={}", spec.arch);
                    let sha_url = format!("{origin}/clients/{dl_slug}/download.sha256?arch={}", spec.arch);
                    match resolve_spec_artifact(cfg, spec) {
                        ResolvedClientArtifact::Local {
                            filename,
                            size_bytes,
                            sha256,
                            ..
                        } => ClientArtifactVariant {
                            arch: spec.arch.to_owned(),
                            filename,
                            download_url: dl_url,
                            sha256_url: sha_url,
                            hosted_locally: true,
                            available: true,
                            size_bytes: Some(size_bytes.to_string()),
                            sha256,
                        },
                        ResolvedClientArtifact::ExternalRedirect { filename, .. } => ClientArtifactVariant {
                            arch: spec.arch.to_owned(),
                            filename,
                            download_url: dl_url,
                            sha256_url: sha_url,
                            hosted_locally: false,
                            available: true,
                            size_bytes: None,
                            sha256: None,
                        },
                        ResolvedClientArtifact::Unavailable { .. } => ClientArtifactVariant {
                            arch: spec.arch.to_owned(),
                            filename: spec.external_filename.to_owned(),
                            download_url: dl_url,
                            sha256_url: sha_url,
                            hosted_locally: false,
                            available: false,
                            size_bytes: None,
                            sha256: None,
                        },
                    }
                })
                .collect();

            let primary = variants.iter().find(|v| v.available).or_else(|| variants.first());
            let (install_script_url, recommended_install_command) = match platform {
                ClientPlatform::Linux | ClientPlatform::Nas | ClientPlatform::Macos => {
                    let script = format!("{origin}/clients/{dl_slug}/install.sh");
                    let cmd = format!("curl -fsSL {script} | sh");
                    (Some(script), Some(cmd))
                }
                ClientPlatform::Windows => {
                    let script = format!("{origin}/clients/windows/install.ps1");
                    let cmd = format!("irm {script} | iex");
                    (Some(script), Some(cmd))
                }
                ClientPlatform::Android | ClientPlatform::Ios => (None, None),
            };

            ClientPlatformCatalog {
                platform: slug.to_owned(),
                supported: !specs.is_empty(),
                available: variants.iter().any(|v| v.available),
                hosted_locally: variants.iter().any(|v| v.hosted_locally),
                install_script_url,
                download_url: primary.map(|v| v.download_url.clone()),
                sha256_url: primary.map(|v| v.sha256_url.clone()),
                recommended_install_command,
                default_arch: primary.map(|v| v.arch.clone()),
                variants,
            }
        })
        .collect();

    ClientDownloadsCatalog {
        origin: origin.to_owned(),
        platforms,
    }
}

pub fn build_client_catalog(origin: &str) -> ClientDownloadsCatalog {
    let cfg = current_config();
    build_client_catalog_in(&cfg, origin)
}

pub fn render_posix_install_script(origin: &str, platform: ClientPlatform) -> laravel::Result<String> {
    let dl_platform = match platform {
        ClientPlatform::Linux | ClientPlatform::Nas => "linux",
        ClientPlatform::Macos => "macos",
        _ => {
            return Err(laravel::abort_with(
                404,
                "Installer script unavailable for this platform.",
            ));
        }
    };
    let clean_origin =
        sanitize_public_origin(origin, false).ok_or_else(|| laravel::abort_with(400, "Invalid server origin."))?;

    Ok(format!(
        r#"#!/bin/sh
set -eu

ROXIFILE_ORIGIN='{clean_origin}'
ROXIFILE_PLATFORM='{dl_platform}'
BIN_DIR="${{HOME}}/.local/bin"
PAIR_LINK=""
FOLDER=""
DEVICE_NAME=""
INSTALL_SERVICE=0
LAUNCH_APP=0

while [ "$#" -gt 0 ]; do
    case "$1" in
        --link)
            [ "$#" -ge 2 ] || {{ echo "Missing value for --link" >&2; exit 2; }}
            PAIR_LINK="$2"
            shift 2
            ;;
        --folder)
            [ "$#" -ge 2 ] || {{ echo "Missing value for --folder" >&2; exit 2; }}
            FOLDER="$2"
            shift 2
            ;;
        --name)
            [ "$#" -ge 2 ] || {{ echo "Missing value for --name" >&2; exit 2; }}
            DEVICE_NAME="$2"
            shift 2
            ;;
        --bin-dir)
            [ "$#" -ge 2 ] || {{ echo "Missing value for --bin-dir" >&2; exit 2; }}
            BIN_DIR="$2"
            shift 2
            ;;
        --install-service)
            INSTALL_SERVICE=1
            shift
            ;;
        --app)
            LAUNCH_APP=1
            shift
            ;;
        roxifile://pair\?*)
            PAIR_LINK="$1"
            shift
            ;;
        *)
            echo "Unknown option: $1" >&2
            exit 2
            ;;
    esac
done

RAW_ARCH="$(uname -m)"
case "$ROXIFILE_PLATFORM:$RAW_ARCH" in
    linux:x86_64|linux:amd64) ARCH="x86_64" ;;
    linux:aarch64|linux:arm64) ARCH="aarch64" ;;
    macos:arm64|macos:aarch64) ARCH="arm64" ;;
    macos:x86_64|macos:amd64) ARCH="x86_64" ;;
    *)
        echo "Unsupported architecture '$RAW_ARCH' for platform '$ROXIFILE_PLATFORM'." >&2
        exit 1
        ;;
esac

DOWNLOAD_URL="${{ROXIFILE_ORIGIN}}/clients/${{ROXIFILE_PLATFORM}}/download?arch=${{ARCH}}"
CHECKSUM_URL="${{ROXIFILE_ORIGIN}}/clients/${{ROXIFILE_PLATFORM}}/download.sha256?arch=${{ARCH}}"

fetch_file() {{
    src="$1"
    dst="$2"
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL "$src" -o "$dst"
    elif command -v wget >/dev/null 2>&1; then
        wget -qO "$dst" "$src"
    else
        echo "Neither curl nor wget is installed." >&2
        exit 1
    fi
}}

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT
DOWNLOAD_FILE="${{TMP_DIR}}/roxifile-mesh-agent.pkg"
CHECKSUM_FILE="${{TMP_DIR}}/roxifile-mesh-agent.sha256"

echo "Downloading RoxiFile Mesh Agent (${{ROXIFILE_PLATFORM}}/${{ARCH}}) from ${{ROXIFILE_ORIGIN}}..."
if ! fetch_file "$DOWNLOAD_URL" "$DOWNLOAD_FILE"; then
    echo "Error: No prebuilt binary for ${{ROXIFILE_PLATFORM}}/${{ARCH}} is hosted on ${{ROXIFILE_ORIGIN}} yet." >&2
    exit 1
fi

if fetch_file "$CHECKSUM_URL" "$CHECKSUM_FILE" 2>/dev/null; then
    EXPECTED_SHA="$(awk 'NR==1 {{print tolower($1)}}' "$CHECKSUM_FILE")"
    case "$EXPECTED_SHA" in
        [0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f])
            if command -v sha256sum >/dev/null 2>&1; then
                ACTUAL_SHA="$(sha256sum "$DOWNLOAD_FILE" | awk '{{print tolower($1)}}')"
            elif command -v shasum >/dev/null 2>&1; then
                ACTUAL_SHA="$(shasum -a 256 "$DOWNLOAD_FILE" | awk '{{print tolower($1)}}')"
            else
                ACTUAL_SHA=""
            fi
            if [ -n "$ACTUAL_SHA" ] && [ "$ACTUAL_SHA" != "$EXPECTED_SHA" ]; then
                echo "SHA-256 verification failed! Expected $EXPECTED_SHA, got $ACTUAL_SHA." >&2
                exit 1
            fi
            ;;
    esac
fi

mkdir -p "$BIN_DIR"
TARGET_BIN="${{BIN_DIR}}/roxifile-mesh-agent"
TMP_BIN="${{BIN_DIR}}/.roxifile-mesh-agent.tmp.$$"

if command -v tar >/dev/null 2>&1 && tar -tzf "$DOWNLOAD_FILE" >/dev/null 2>&1; then
    EXTRACT_DIR="${{TMP_DIR}}/extract"
    mkdir -p "$EXTRACT_DIR"
    tar -xzf "$DOWNLOAD_FILE" -C "$EXTRACT_DIR"
    FOUND_BIN="$(find "$EXTRACT_DIR" -type f -name 'roxifile-mesh-agent' | head -n 1 || true)"
    if [ -z "$FOUND_BIN" ]; then
        echo "Error: Archive did not contain roxifile-mesh-agent binary." >&2
        exit 1
    fi
    cp "$FOUND_BIN" "$TMP_BIN"
else
    cp "$DOWNLOAD_FILE" "$TMP_BIN"
fi

chmod 0755 "$TMP_BIN"
mv "$TMP_BIN" "$TARGET_BIN"

if [ "$ROXIFILE_PLATFORM" = "macos" ] && command -v xattr >/dev/null 2>&1; then
    xattr -d com.apple.quarantine "$TARGET_BIN" 2>/dev/null || true
fi

if [ "$ROXIFILE_PLATFORM" = "linux" ]; then
    DESKTOP_DIR="${{HOME}}/.local/share/applications"
    if mkdir -p "$DESKTOP_DIR" 2>/dev/null; then
        cat >"${{DESKTOP_DIR}}/roxifile-mesh-agent.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=RoxiFile Mesh Agent
Exec="${{TARGET_BIN}}" app --link %u
Terminal=false
NoDisplay=true
MimeType=x-scheme-handler/roxifile;
EOF
        if command -v xdg-mime >/dev/null 2>&1; then
            xdg-mime default roxifile-mesh-agent.desktop x-scheme-handler/roxifile >/dev/null 2>&1 || true
        fi
    fi
fi

echo "Installed RoxiFile Mesh Agent to ${{TARGET_BIN}}"

if [ -n "$PAIR_LINK" ]; then
    set -- connect "$PAIR_LINK"
    if [ -n "$FOLDER" ]; then
        set -- "$@" --folder "$FOLDER"
    fi
    if [ -n "$DEVICE_NAME" ]; then
        set -- "$@" --name "$DEVICE_NAME"
    fi
    if [ "$INSTALL_SERVICE" -eq 1 ]; then
        set -- "$@" --install-service
    fi
    exec "$TARGET_BIN" "$@"
fi

if [ "$LAUNCH_APP" -eq 1 ]; then
    exec "$TARGET_BIN" app
fi

case ":${{PATH:-}}:" in
    *":${{BIN_DIR}}:"*) ;;
    *)
        echo "Note: add ${{BIN_DIR}} to your PATH, e.g.:"
        echo "  export PATH=\"${{BIN_DIR}}:\$PATH\""
        ;;
esac

echo "Next steps:"
echo "  ${{TARGET_BIN}} app"
echo "  ${{TARGET_BIN}} connect 'roxifile://pair?...' --folder ~/RoxiFile"
"#
    ))
}

pub fn render_windows_install_script(origin: &str) -> laravel::Result<String> {
    let clean_origin =
        sanitize_public_origin(origin, false).ok_or_else(|| laravel::abort_with(400, "Invalid server origin."))?;

    Ok(format!(
        r#"$ErrorActionPreference = "Stop"
$Origin = '{clean_origin}'
$InstallDir = Join-Path $env:LOCALAPPDATA "RoxiFile\bin"
$BinPath = Join-Path $InstallDir "roxifile-mesh-agent.exe"
$TmpDir = Join-Path $env:TEMP ("roxifile-install-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $TmpDir -Force | Out-Null

try {{
    $DownloadUrl = "$Origin/clients/windows/download?arch=x86_64"
    $ChecksumUrl = "$Origin/clients/windows/download.sha256?arch=x86_64"
    $PkgPath = Join-Path $TmpDir "roxifile-mesh-agent.pkg"
    Write-Host "Downloading RoxiFile Mesh Agent from $Origin..."
    Invoke-WebRequest -Uri $DownloadUrl -OutFile $PkgPath -UseBasicParsing

    try {{
        $ChecksumText = (Invoke-WebRequest -Uri $ChecksumUrl -UseBasicParsing).Content
        $ExpectedSha = ($ChecksumText -split "\s+")[0].ToLowerInvariant()
        if ($ExpectedSha -match "^[0-9a-f]{{64}}$") {{
            $ActualSha = (Get-FileHash -Path $PkgPath -Algorithm SHA256).Hash.ToLowerInvariant()
            if ($ActualSha -ne $ExpectedSha) {{
                throw "SHA-256 verification failed! Expected $ExpectedSha, got $ActualSha."
            }}
        }}
    }} catch [System.Net.WebException] {{
        # Checksum sidecar is optional when external release omits it.
    }}

    New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
    $Bytes = [System.IO.File]::ReadAllBytes($PkgPath)
    if ($Bytes.Length -ge 4 -and $Bytes[0] -eq 0x50 -and $Bytes[1] -eq 0x4B) {{
        $ExtractDir = Join-Path $TmpDir "extract"
        Expand-Archive -Path $PkgPath -DestinationPath $ExtractDir -Force
        $Exe = Get-ChildItem -Path $ExtractDir -Filter "roxifile-mesh-agent.exe" -Recurse | Select-Object -First 1
        if (-not $Exe) {{
            throw "Archive did not contain roxifile-mesh-agent.exe."
        }}
        Copy-Item -LiteralPath $Exe.FullName -Destination $BinPath -Force
    }} else {{
        Copy-Item -LiteralPath $PkgPath -Destination $BinPath -Force
    }}

    $UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
    if (-not $UserPath) {{ $UserPath = "" }}
    if ($UserPath -notlike "*$InstallDir*") {{
        $NewPath = if ($UserPath.Trim().Length -gt 0) {{ "$UserPath;$InstallDir" }} else {{ $InstallDir }}
        [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
    }}

    $ProtoKey = "HKCU:\Software\Classes\roxifile"
    New-Item -Path "$ProtoKey\shell\open\command" -Force | Out-Null
    Set-ItemProperty -Path $ProtoKey -Name "(Default)" -Value "URL:RoxiFile Pairing Link"
    Set-ItemProperty -Path $ProtoKey -Name "URL Protocol" -Value ""
    Set-ItemProperty -Path "$ProtoKey\shell\open\command" -Name "(Default)" -Value "`"$BinPath`" app --link `"%1`""

    Write-Host "Installed RoxiFile Mesh Agent to $BinPath"
    if ($env:ROXIFILE_PAIR_LINK -and $env:ROXIFILE_PAIR_LINK.StartsWith("roxifile://pair?")) {{
        $Args = @("connect", $env:ROXIFILE_PAIR_LINK)
        if ($env:ROXIFILE_FOLDER) {{
            $Args += @("--folder", $env:ROXIFILE_FOLDER)
        }}
        & $BinPath @Args
    }} else {{
        Write-Host "Next step: run `"$BinPath`" app"
    }}
}} finally {{
    if (Test-Path -LiteralPath $TmpDir) {{
        Remove-Item -LiteralPath $TmpDir -Recurse -Force -ErrorAction SilentlyContinue
    }}
}}
"#
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn sanitizes_origins_and_release_base_urls_strictly() {
        assert_eq!(
            sanitize_public_origin("https://t-k4zdyjcy.go.altare.global/", true).as_deref(),
            Some("https://t-k4zdyjcy.go.altare.global")
        );
        assert_eq!(
            sanitize_public_origin("http://127.0.0.1:8000", false).as_deref(),
            Some("http://127.0.0.1:8000")
        );
        assert_eq!(sanitize_public_origin("http://files.example.com", true), None);
        assert_eq!(sanitize_public_origin("https://files.example.com/sub", true), None);
        assert_eq!(
            sanitize_public_origin("https://user:pass@files.example.com", true),
            None
        );
        assert_eq!(sanitize_public_origin("https://files.example.com?a=1", true), None);
        assert_eq!(sanitize_public_origin("javascript:alert(1)", false), None);

        assert_eq!(
            sanitize_release_base_url("https://github.com/org/repo/releases/latest/download/").as_deref(),
            Some("https://github.com/org/repo/releases/latest/download")
        );
        assert_eq!(sanitize_release_base_url("http://insecure.example"), None);
        assert_eq!(sanitize_release_base_url("https://evil.test/$(id)"), None);
        assert_eq!(sanitize_release_base_url("https://evil.test/'bad'"), None);
    }

    #[test]
    fn resolves_local_artifacts_sidecars_and_external_fallback() {
        let tmp = tempfile::tempdir().unwrap();
        let file_path = tmp.path().join("roxifile-mesh-agent-linux-x86_64.tar.gz");
        std::fs::write(&file_path, b"demo-binary-payload").unwrap();
        let sidecar = tmp.path().join("roxifile-mesh-agent-linux-x86_64.tar.gz.sha256");
        let fake_hash = "a".repeat(64);
        std::fs::write(
            &sidecar,
            format!("{fake_hash}  roxifile-mesh-agent-linux-x86_64.tar.gz\n"),
        )
        .unwrap();

        let cfg = ClientDownloads {
            artifacts_dir: tmp.path().display().to_string(),
            release_base_url: "https://downloads.example.com/v1".to_owned(),
        };

        match resolve_client_artifact_in(&cfg, ClientPlatform::Linux, Some("amd64")) {
            ResolvedClientArtifact::Local {
                filename,
                size_bytes,
                sha256,
                ..
            } => {
                assert_eq!(filename, "roxifile-mesh-agent-linux-x86_64.tar.gz");
                assert_eq!(size_bytes, 19);
                assert_eq!(sha256.as_deref(), Some(fake_hash.as_str()));
            }
            _ => panic!("expected local artifact"),
        }

        // Fallback to release_base_url when macOS artifact is absent locally.
        match resolve_client_artifact_in(&cfg, ClientPlatform::Macos, Some("arm64")) {
            ResolvedClientArtifact::ExternalRedirect { download_url, .. } => {
                assert_eq!(
                    download_url,
                    "https://downloads.example.com/v1/roxifile-mesh-agent-macos-arm64.tar.gz"
                );
            }
            _ => panic!("expected external redirect"),
        }

        // Traversal attempt in arch is rejected cleanly.
        match resolve_client_artifact_in(&cfg, ClientPlatform::Linux, Some("../../etc/passwd")) {
            ResolvedClientArtifact::Unavailable { expected_filename } => assert_eq!(expected_filename, None),
            _ => panic!("expected unavailable for invalid arch"),
        }

        // iOS is unsupported.
        let catalog = build_client_catalog_in(&cfg, "https://files.example.com");
        let ios = catalog.platforms.iter().find(|p| p.platform == "ios").unwrap();
        assert!(!ios.supported);
        assert!(!ios.available);
    }

    #[test]
    fn rendered_posix_install_scripts_pass_sh_syntax_check() {
        for platform in [ClientPlatform::Linux, ClientPlatform::Nas, ClientPlatform::Macos] {
            let script = render_posix_install_script("https://files.example.com", platform).unwrap();
            let tmp = tempfile::tempdir().unwrap();
            let script_path = tmp.path().join("install.sh");
            std::fs::write(&script_path, &script).unwrap();
            let status = Command::new("sh").arg("-n").arg(&script_path).status().unwrap();
            assert!(status.success(), "sh -n failed for {}", platform.slug());
        }
        assert!(render_posix_install_script("https://files.example.com", ClientPlatform::Windows).is_err());
        let ps1 = render_windows_install_script("https://files.example.com").unwrap();
        assert!(ps1.contains("HKCU:\\Software\\Classes\\roxifile"));
        assert!(ps1.contains("$env:ROXIFILE_PAIR_LINK"));
    }
}
