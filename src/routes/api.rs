use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::readiness;

pub fn routes(route: &mut Router) {
    route.get("/version", async || Json(json!({ "laravel": laravel::VERSION })));

    route.get("/ready", readiness::show);

    route.fallback(async || laravel::abort(404));
}
