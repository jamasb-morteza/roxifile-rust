use laravel::http::Method;
use laravel::http::middleware::{LimitBody, PreventRequestForgery};
use laravel::prelude::*;

use crate::http::handlers::{download, files, tus, welcome};
use crate::support::transfers::durable::spool::MAX_CHUNK;

pub fn routes(route: &mut Router) {
    route.get("/", welcome::show);
    route.get("/files", files::page);
    route.get("/files/verified", files::verified);
    route.on(&[Method::GET, Method::HEAD], "/files/{id}/download", download::show);
    route
        .on(
            &[Method::GET, Method::POST],
            "/files/{id}/download-status",
            download::prepare,
        )
        .middleware(LimitBody::bytes(0));
    route
        .post("/files/{id}/copy", files::copy_file)
        .middleware(LimitBody::bytes(8192));
    route
        .patch("/files/{id}/download-status", download::control)
        .middleware(LimitBody::bytes(1024));
    route.get("/directories", files::directories);
    route.get("/directories/{id}/breadcrumbs", files::breadcrumbs);
    route
        .post("/directories", files::create_directory)
        .middleware(LimitBody::bytes(8192));
    route
        .patch("/directories/{id}", files::change_directory)
        .middleware(LimitBody::bytes(8192));
    route
        .patch("/files/{id}", files::change_file)
        .middleware(LimitBody::bytes(8192));

    // TUS stays in the stateful web group so session authentication and CSRF
    // protection remain active. PATCH bodies are bounded independently of file size.
    route.options("/tus", tus::options);
    route.options("/tus/{id}", tus::options);
    route.post("/tus", tus::create).middleware(LimitBody::bytes(0));
    route
        .on(&[Method::HEAD], "/tus/{id}", tus::head)
        .middleware(LimitBody::bytes(0));
    route
        .patch("/tus/{id}", tus::patch)
        .middleware(LimitBody::bytes(MAX_CHUNK));
    route.delete("/tus/{id}", tus::delete).middleware(LimitBody::bytes(0));

    route
        .fallback(async || laravel::abort(404))
        .without_middleware::<PreventRequestForgery>();
}
