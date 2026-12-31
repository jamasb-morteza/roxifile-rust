use laravel::http::{File, Redirect};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use super::super::super::actions::clients::{self, ResolvedClientArtifact};
use super::super::super::dto::clients::ClientPlatform;

#[laravel::query]
pub struct ClientDownloadQuery {
    arch: Option<String>,
}

fn parse_platform(raw: &str) -> laravel::Result<ClientPlatform> {
    ClientPlatform::parse(raw).ok_or_else(|| laravel::abort_with(404, "Unknown client platform."))
}

pub async fn manifest(request: Request) -> laravel::Result<Response> {
    let origin = clients::resolve_public_origin(&request.origin())?;
    let catalog = clients::build_client_catalog(&origin);
    Ok(Response::new(serde_json::to_string(&catalog)?)
        .with_status(StatusCode::OK)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "public, max-age=60")
        .with_header("X-Content-Type-Options", "nosniff"))
}

pub async fn app_page(request: Request) -> laravel::Result<Page> {
    let origin = clients::resolve_public_origin(&request.origin())?;
    let catalog = clients::build_client_catalog(&origin);
    Ok(inertia::render(
        "Public/AppDownload",
        props! {
            "catalog" => catalog,
            "app_origin" => origin,
        },
    ))
}

pub async fn install_sh(Params(platform): Params<String>, request: Request) -> laravel::Result<Response> {
    let parsed = parse_platform(&platform)?;
    let origin = clients::resolve_public_origin(&request.origin())?;
    let script = clients::render_posix_install_script(&origin, parsed)?;
    Ok(Response::new(script)
        .with_status(StatusCode::OK)
        .with_header("Content-Type", "text/x-shellscript; charset=utf-8")
        .with_header("Cache-Control", "public, max-age=300")
        .with_header("X-Content-Type-Options", "nosniff"))
}

pub async fn install_ps1(Params(platform): Params<String>, request: Request) -> laravel::Result<Response> {
    let parsed = parse_platform(&platform)?;
    if parsed != ClientPlatform::Windows {
        return Err(laravel::abort_with(
            404,
            "PowerShell installer is only available for Windows.",
        ));
    }
    let origin = clients::resolve_public_origin(&request.origin())?;
    let script = clients::render_windows_install_script(&origin)?;
    Ok(Response::new(script)
        .with_status(StatusCode::OK)
        .with_header("Content-Type", "text/plain; charset=utf-8")
        .with_header("Cache-Control", "public, max-age=300")
        .with_header("X-Content-Type-Options", "nosniff"))
}

pub async fn download(
    Params(platform): Params<String>,
    Query(query): Query<ClientDownloadQuery>,
    _request: Request,
) -> laravel::Result<Response> {
    let parsed = parse_platform(&platform)?;
    match clients::resolve_client_artifact(parsed, query.arch.as_deref()) {
        ResolvedClientArtifact::Local { path, filename, .. } => Ok(File::download(path)
            .name(filename)
            .into_response()
            .with_header("x-content-type-options", "nosniff")),
        ResolvedClientArtifact::ExternalRedirect { download_url, .. } => Ok(Redirect::to(download_url)
            .into_response()
            .with_header("cache-control", "no-store")),
        ResolvedClientArtifact::Unavailable { expected_filename } => {
            let body = serde_json::json!({
                "message": "Client package is not hosted on this server yet.",
                "platform": parsed.slug(),
                "expected_filename": expected_filename,
            });
            Ok(Response::new(serde_json::to_string(&body)?)
                .with_status(StatusCode::NOT_FOUND)
                .with_header("Content-Type", "application/json")
                .with_header("Cache-Control", "no-store")
                .with_header("X-Content-Type-Options", "nosniff"))
        }
    }
}

pub async fn checksum(
    Params(platform): Params<String>,
    Query(query): Query<ClientDownloadQuery>,
    _request: Request,
) -> laravel::Result<Response> {
    let parsed = parse_platform(&platform)?;
    match clients::resolve_client_artifact(parsed, query.arch.as_deref()) {
        ResolvedClientArtifact::Local {
            filename,
            sha256: Some(hash),
            ..
        } => Ok(Response::new(format!("{hash}  {filename}\n"))
            .with_status(StatusCode::OK)
            .with_header("Content-Type", "text/plain; charset=utf-8")
            .with_header("Cache-Control", "public, max-age=300")
            .with_header("X-Content-Type-Options", "nosniff")),
        ResolvedClientArtifact::ExternalRedirect { sha256_url, .. } => Ok(Redirect::to(sha256_url)
            .into_response()
            .with_header("cache-control", "no-store")),
        _ => Err(laravel::abort_with(404, "Client checksum unavailable.")),
    }
}
