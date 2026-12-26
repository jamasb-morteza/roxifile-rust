use crate::domains::storage::actions::mesh::authenticate_mesh_device;
use laravel::{
    http::{Next, Request, Response, middleware},
    rate_limit::{self, Limit},
};

#[middleware]
pub async fn admit_mesh_chunk(mut request: Request, next: Next) -> laravel::Result<Response> {
    let failures = format!("mesh-chunk-auth:{}", request.ip_network());
    let limit = Limit::per_minute(60);
    rate_limit::check(&failures, limit).await??;
    let device = match authenticate_mesh_device(
        request.header("authorization"),
        request.header("x-roxifile-session"),
        false,
    )
    .await
    {
        Ok(device) => device,
        Err(error) => {
            if error.status().is_client_error() {
                rate_limit::hit(&failures, limit).await?;
            }
            return Err(error);
        }
    };
    // At the default 8 MiB/s a single agent needs 16 chunk requests per second.
    rate_limit::attempt(&format!("mesh-chunks:{}", device.device_id), Limit::per_second(64)).await??;
    request.extensions_mut().insert(device);
    Ok(next.run(request).await)
}
