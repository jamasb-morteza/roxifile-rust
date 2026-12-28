use std::time::{SystemTime, UNIX_EPOCH};

use laravel::http::{
    Method, StatusCode,
    client::{Client, Response},
};
use laravel::time::ToSpan;
use ring::hmac;
use sha2::{Digest, Sha256};
use url::Url;

pub const EMPTY_SHA256_HEX: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
pub const S3_MULTIPART_PART_BYTES: usize = 5 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct S3ClientConfig {
    pub endpoint_url: String,
    pub region: String,
    pub bucket: String,
    pub key_prefix: String,
    pub access_key_id: String,
    pub secret_access_key: String,
    pub path_style: bool,
}

#[derive(Clone, Debug)]
pub struct SigV4Headers {
    pub authorization: String,
    pub amz_date: String,
    pub content_sha256: String,
}

pub fn validate_s3_endpoint(raw: &str) -> laravel::Result<Url> {
    let trimmed = raw.trim();
    let parsed = Url::parse(trimmed).map_err(|_| laravel::abort_with(422, "Invalid S3 endpoint URL."))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(laravel::abort_with(422, "S3 endpoint must use http:// or https://."));
    }
    if parsed.host_str().is_none() || !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(laravel::abort_with(422, "Invalid S3 endpoint host or credentials."));
    }
    Ok(parsed)
}

fn aws_uri_encode(input: &str, encode_slash: bool) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        let unreserved = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~');
        if unreserved || (!encode_slash && byte == b'/') {
            out.push(byte as char);
        } else {
            use std::fmt::Write as _;
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

pub fn build_target_url(cfg: &S3ClientConfig, object_key: Option<&str>) -> laravel::Result<Url> {
    let base = validate_s3_endpoint(&cfg.endpoint_url)?;
    let prefix = cfg.key_prefix.trim_matches('/');
    let key = object_key.map(|k| k.trim_matches('/')).filter(|k| !k.is_empty());

    let mut path_segments: Vec<String> = Vec::new();
    let push_encoded = |segments: &mut Vec<String>, raw: &str| {
        for seg in raw.split('/') {
            if !seg.is_empty() {
                segments.push(aws_uri_encode(seg, true));
            }
        }
    };
    push_encoded(&mut path_segments, base.path());
    if cfg.path_style {
        push_encoded(&mut path_segments, &cfg.bucket);
    }
    if !prefix.is_empty() {
        push_encoded(&mut path_segments, prefix);
    }
    if let Some(k) = key {
        push_encoded(&mut path_segments, k);
    }

    let mut target = base;
    if !cfg.path_style
        && let Some(host) = target.host_str().map(str::to_owned)
    {
        let bucket_host = format!("{}.{host}", cfg.bucket);
        target
            .set_host(Some(&bucket_host))
            .map_err(|_| laravel::abort_with(422, "Invalid bucket hostname."))?;
    }
    let joined = format!("/{}", path_segments.join("/"));
    target.set_path(&joined);
    Ok(target)
}

fn sha256_hex_bytes(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    hex_lower(&digest)
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
    }
    s
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> Vec<u8> {
    let k = hmac::Key::new(hmac::HMAC_SHA256, key);
    hmac::sign(&k, data).as_ref().to_vec()
}

/// Formats `SystemTime` into `(YYYYMMDD, YYYYMMDDTHHMMSSZ)` UTC strings via Howard Hinnant's civil algorithm.
pub fn utc_amz_timestamps(now: SystemTime) -> (String, String) {
    let secs = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3_600;
    let min = (rem % 3_600) / 60;
    let sec = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + i64::from(m <= 2);

    let date_stamp = format!("{year:04}{m:02}{d:02}");
    let amz_date = format!("{date_stamp}T{hour:02}{min:02}{sec:02}Z");
    (date_stamp, amz_date)
}

pub fn sign_v4_headers(
    method: &str,
    url: &Url,
    region: &str,
    access_key: &str,
    secret_key: &str,
    payload: &[u8],
    now: SystemTime,
) -> SigV4Headers {
    let (date_stamp, amz_date) = utc_amz_timestamps(now);
    let payload_hash = if payload.is_empty() {
        EMPTY_SHA256_HEX.to_owned()
    } else {
        sha256_hex_bytes(payload)
    };
    let host_header = match (url.host_str(), url.port()) {
        (Some(h), Some(p)) => format!("{h}:{p}"),
        (Some(h), None) => h.to_owned(),
        _ => String::new(),
    };
    let canonical_uri = if url.path().is_empty() { "/" } else { url.path() };
    let canonical_query = url.query().unwrap_or("");
    let canonical_headers = format!("host:{host_header}\nx-amz-content-sha256:{payload_hash}\nx-amz-date:{amz_date}\n");
    let signed_headers = "host;x-amz-content-sha256;x-amz-date";

    let canonical_request =
        format!("{method}\n{canonical_uri}\n{canonical_query}\n{canonical_headers}\n{signed_headers}\n{payload_hash}");
    let scope = format!("{date_stamp}/{region}/s3/aws4_request");
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
        sha256_hex_bytes(canonical_request.as_bytes())
    );

    let k_secret = format!("AWS4{secret_key}");
    let k_date = hmac_sha256(k_secret.as_bytes(), date_stamp.as_bytes());
    let k_region = hmac_sha256(&k_date, region.as_bytes());
    let k_service = hmac_sha256(&k_region, b"s3");
    let k_signing = hmac_sha256(&k_service, b"aws4_request");
    let signature = hex_lower(&hmac_sha256(&k_signing, string_to_sign.as_bytes()));

    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential={access_key}/{scope}, SignedHeaders={signed_headers}, Signature={signature}"
    );

    SigV4Headers {
        authorization,
        amz_date,
        content_sha256: payload_hash,
    }
}

fn s3_http_client(url: &Url, timeout_secs: i64) -> Client {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let is_loopback = url
        .host_str()
        .map(str::to_ascii_lowercase)
        .is_some_and(|h| h == "127.0.0.1" || h == "localhost" || h == "[::1]");
    let client = Client::new().timeout(timeout_secs.seconds());
    if is_loopback {
        return client.configure_transport(|transport| transport.no_proxy());
    }
    client
}

fn encode_canonical_query(query: &[(&str, &str)]) -> String {
    let mut sorted: Vec<(&str, &str)> = query.to_vec();
    sorted.sort_by(|a, b| a.0.cmp(b.0).then_with(|| a.1.cmp(b.1)));
    sorted
        .into_iter()
        .map(|(k, v)| format!("{}={}", aws_uri_encode(k, true), aws_uri_encode(v, true)))
        .collect::<Vec<_>>()
        .join("&")
}

async fn signed_request(
    cfg: &S3ClientConfig,
    method: Method,
    object_key: Option<&str>,
    query: &[(&str, &str)],
    range: Option<&str>,
    body: Vec<u8>,
) -> laravel::Result<Response> {
    let is_probe = method == Method::HEAD && object_key.is_none();
    let mut url = build_target_url(cfg, object_key)?;
    if !query.is_empty() {
        let encoded_query = encode_canonical_query(query);
        url.set_query(Some(&encoded_query));
    }
    let sig = sign_v4_headers(
        method.as_str(),
        &url,
        &cfg.region,
        &cfg.access_key_id,
        &cfg.secret_access_key,
        &body,
        SystemTime::now(),
    );
    let timeout_secs = if is_probe { 10 } else { 60 };
    let client = s3_http_client(&url, timeout_secs);
    let mut req = client
        .request(method, url.as_str())
        .header("Authorization", sig.authorization)
        .header("x-amz-date", sig.amz_date)
        .header("x-amz-content-sha256", sig.content_sha256);
    if let Some(range_header) = range {
        req = req.header("Range", range_header);
    }
    if !body.is_empty() {
        req = req.body(body, "application/octet-stream");
    }
    Ok(req.await?)
}

pub async fn probe_bucket(cfg: &S3ClientConfig) -> bool {
    match signed_request(cfg, Method::HEAD, None, &[], None, Vec::new()).await {
        Ok(resp) => resp.successful(),
        Err(_) => false,
    }
}

pub async fn head_object(cfg: &S3ClientConfig, object_key: &str) -> laravel::Result<Option<u64>> {
    let resp = signed_request(cfg, Method::HEAD, Some(object_key), &[], None, Vec::new()).await?;
    if resp.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !resp.successful() {
        return Err(laravel::abort_with(502, "S3 HeadObject failed."));
    }
    let len = resp
        .header("content-length")
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    Ok(Some(len))
}

pub async fn put_object(cfg: &S3ClientConfig, object_key: &str, bytes: Vec<u8>) -> laravel::Result<()> {
    let resp = signed_request(cfg, Method::PUT, Some(object_key), &[], None, bytes).await?;
    if !resp.successful() {
        return Err(laravel::abort_with(502, "S3 PutObject failed."));
    }
    Ok(())
}

pub async fn create_multipart_upload(cfg: &S3ClientConfig, object_key: &str) -> laravel::Result<String> {
    let resp = signed_request(
        cfg,
        Method::POST,
        Some(object_key),
        &[("uploads", "")],
        None,
        Vec::new(),
    )
    .await?;
    if !resp.successful() {
        return Err(laravel::abort_with(502, "S3 CreateMultipartUpload failed."));
    }
    let xml = resp.text();
    parse_upload_id_xml(&xml).ok_or_else(|| laravel::abort_with(502, "S3 CreateMultipartUpload missing UploadId."))
}

pub async fn upload_part(
    cfg: &S3ClientConfig,
    object_key: &str,
    upload_id: &str,
    part_number: u32,
    bytes: Vec<u8>,
) -> laravel::Result<String> {
    let part_str = part_number.to_string();
    let resp = signed_request(
        cfg,
        Method::PUT,
        Some(object_key),
        &[("partNumber", part_str.as_str()), ("uploadId", upload_id)],
        None,
        bytes,
    )
    .await?;
    if !resp.successful() {
        return Err(laravel::abort_with(502, "S3 UploadPart failed."));
    }
    let etag = resp
        .header("etag")
        .map(|s| s.trim().trim_matches('"').to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("part-{part_number}"));
    Ok(etag)
}

pub async fn complete_multipart_upload(
    cfg: &S3ClientConfig,
    object_key: &str,
    upload_id: &str,
    parts: &[(u32, String)],
) -> laravel::Result<()> {
    let mut xml = String::from("<CompleteMultipartUpload>");
    for (part_number, etag) in parts {
        use std::fmt::Write as _;
        let _ = write!(
            xml,
            "<Part><PartNumber>{part_number}</PartNumber><ETag>\"{etag}\"</ETag></Part>"
        );
    }
    xml.push_str("</CompleteMultipartUpload>");
    let resp = signed_request(
        cfg,
        Method::POST,
        Some(object_key),
        &[("uploadId", upload_id)],
        None,
        xml.into_bytes(),
    )
    .await?;
    if !resp.successful() {
        return Err(laravel::abort_with(502, "S3 CompleteMultipartUpload failed."));
    }
    Ok(())
}

pub async fn abort_multipart_upload(cfg: &S3ClientConfig, object_key: &str, upload_id: &str) -> laravel::Result<()> {
    let resp = signed_request(
        cfg,
        Method::DELETE,
        Some(object_key),
        &[("uploadId", upload_id)],
        None,
        Vec::new(),
    )
    .await?;
    if !resp.successful() {
        return Err(laravel::abort_with(502, "S3 AbortMultipartUpload failed."));
    }
    Ok(())
}

#[allow(dead_code)]
pub async fn get_object(cfg: &S3ClientConfig, object_key: &str) -> laravel::Result<Vec<u8>> {
    let resp = signed_request(cfg, Method::GET, Some(object_key), &[], None, Vec::new()).await?;
    if !resp.successful() {
        return Err(laravel::abort_with(502, "S3 GetObject failed."));
    }
    Ok(resp.bytes().to_vec())
}

pub async fn get_object_range(
    cfg: &S3ClientConfig,
    object_key: &str,
    start: u64,
    end_inclusive: u64,
) -> laravel::Result<Vec<u8>> {
    if end_inclusive < start {
        return Err(laravel::abort_with(422, "Invalid S3 range bounds."));
    }
    let range_hdr = format!("bytes={start}-{end_inclusive}");
    let resp = signed_request(cfg, Method::GET, Some(object_key), &[], Some(&range_hdr), Vec::new()).await?;
    if resp.status() != StatusCode::PARTIAL_CONTENT && resp.status() != StatusCode::OK {
        return Err(laravel::abort_with(502, "S3 ranged GetObject failed."));
    }
    let expected = usize::try_from(end_inclusive - start + 1)?;
    let bytes = resp.bytes().to_vec();
    if bytes.len() != expected {
        return Err(laravel::abort_with(502, "S3 ranged GetObject length mismatch."));
    }
    Ok(bytes)
}

pub async fn delete_object(cfg: &S3ClientConfig, object_key: &str) -> laravel::Result<()> {
    let resp = signed_request(cfg, Method::DELETE, Some(object_key), &[], None, Vec::new()).await?;
    if !resp.successful() {
        return Err(laravel::abort_with(502, "S3 DeleteObject failed."));
    }
    Ok(())
}

fn parse_upload_id_xml(xml: &str) -> Option<String> {
    let open = "<UploadId>";
    let close = "</UploadId>";
    let start = xml.find(open)? + open.len();
    let rest = &xml[start..];
    let end = rest.find(close)?;
    let trimmed = rest[..end].trim();
    (!trimmed.is_empty() && trimmed.len() <= 256).then(|| trimmed.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn builds_valid_aws_sigv4_headers_and_utc_stamps() {
        let (date, iso) = utc_amz_timestamps(UNIX_EPOCH + Duration::from_secs(1_700_000_000));
        assert_eq!(date, "20231114");
        assert_eq!(iso, "20231114T221320Z");

        let url = Url::parse("http://127.0.0.1:9000/roxifile-bucket/folder/hello.txt").unwrap();
        let headers = sign_v4_headers(
            "PUT",
            &url,
            "us-east-1",
            "AKIA_DEMO",
            "secret-demo",
            b"hello-s3",
            UNIX_EPOCH + Duration::from_secs(1_700_000_000),
        );
        assert!(
            headers
                .authorization
                .starts_with("AWS4-HMAC-SHA256 Credential=AKIA_DEMO/20231114/us-east-1/s3/aws4_request")
        );
        assert_eq!(headers.amz_date, "20231114T221320Z");
        assert_ne!(headers.content_sha256, EMPTY_SHA256_HEX);
    }

    fn unit_http_app() -> laravel::Application {
        laravel::Application::configure()
            .replace_env(laravel::config::Env::default())
            .with_envs([
                ("APP_ENV", "testing"),
                ("DB_CONNECTION", "postgres"),
                (
                    "DATABASE_URL",
                    "postgresql://roxifile_rust_test@127.0.0.1:5432/roxi_storage_test",
                ),
                ("DB_TIME_PRECISION", "6"),
                ("DB_MAX_CONNECTIONS", "10"),
            ])
            .create()
    }

    #[tokio::test]
    async fn put_get_delete_and_probe_send_signed_requests_to_s3_endpoint() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut buf = [0u8; 8192];
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    let raw = String::from_utf8_lossy(&buf[..n]);
                    assert!(raw.contains("AWS4-HMAC-SHA256"));
                    let first = raw.lines().next().unwrap_or("");
                    let body = if first.starts_with("GET ") {
                        b"s3-payload".as_slice()
                    } else {
                        b""
                    };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                    if !body.is_empty() {
                        let _ = stream.write_all(body).await;
                    }
                });
            }
        });

        let cfg = S3ClientConfig {
            endpoint_url: format!("http://{addr}"),
            region: "us-east-1".to_owned(),
            bucket: "demo-bucket".to_owned(),
            key_prefix: "users/1".to_owned(),
            access_key_id: "AKIA_TEST".to_owned(),
            secret_access_key: "SECRET_TEST".to_owned(),
            path_style: true,
        };

        let app = unit_http_app();
        app.scope(async || {
            assert!(probe_bucket(&cfg).await);
            put_object(&cfg, "hello.txt", b"s3-payload".to_vec()).await.unwrap();
            assert_eq!(get_object(&cfg, "hello.txt").await.unwrap(), b"s3-payload");
            delete_object(&cfg, "hello.txt").await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn s3_client_supports_laravel_http_fake() {
        let cfg = S3ClientConfig {
            endpoint_url: "https://s3.example.test".to_owned(),
            region: "us-east-1".to_owned(),
            bucket: "demo-bucket".to_owned(),
            key_prefix: "users/1".to_owned(),
            access_key_id: "AKIA_TEST".to_owned(),
            secret_access_key: "SECRET_TEST".to_owned(),
            path_style: true,
        };

        let app = unit_http_app();
        app.scope(async || {
            let http = laravel::http::client::fake()
                .with(
                    "s3.example.test/*",
                    laravel::http::client::response().body("faked-bytes"),
                )
                .prevent_stray_requests();

            assert!(probe_bucket(&cfg).await);
            assert_eq!(get_object(&cfg, "hello.txt").await.unwrap(), b"faked-bytes");
            http.assert_sent(|req| {
                req.url() == "https://s3.example.test/demo-bucket/users/1/hello.txt"
                    && req
                        .header("authorization")
                        .is_some_and(|v| v.starts_with("AWS4-HMAC-SHA256 "))
            });
        })
        .await;
    }

    #[test]
    fn parses_multipart_upload_id_and_canonical_query_sigv4() {
        let xml = "<InitiateMultipartUploadResult><UploadId>up-123-abc</UploadId></InitiateMultipartUploadResult>";
        assert_eq!(parse_upload_id_xml(xml).as_deref(), Some("up-123-abc"));
        assert_eq!(parse_upload_id_xml("<UploadId>   </UploadId>"), None);

        let url = Url::parse("http://127.0.0.1:9000/roxifile-bucket/key.bin?partNumber=2&uploadId=up-123").unwrap();
        let headers = sign_v4_headers(
            "PUT",
            &url,
            "us-east-1",
            "AKIA_DEMO",
            "secret-demo",
            b"part-bytes",
            UNIX_EPOCH + Duration::from_secs(1_700_000_000),
        );
        assert!(
            headers
                .authorization
                .contains("SignedHeaders=host;x-amz-content-sha256;x-amz-date")
        );
    }

    #[test]
    fn path_style_and_query_use_rfc3986_aws_encoding_without_double_encoding() {
        let cfg = S3ClientConfig {
            endpoint_url: "http://127.0.0.1:9000".to_owned(),
            region: "us-east-1".to_owned(),
            bucket: "minio-bucket".to_owned(),
            key_prefix: String::new(),
            access_key_id: "AKIA_MINIO".to_owned(),
            secret_access_key: "secret-minio".to_owned(),
            path_style: true,
        };
        let url = build_target_url(&cfg, Some("uploads/7/my report (1)+گزارش.txt")).unwrap();
        assert_eq!(
            url.path(),
            "/minio-bucket/uploads/7/my%20report%20%281%29%2B%DA%AF%D8%B2%D8%A7%D8%B1%D8%B4.txt"
        );
        assert!(!url.path().contains("%25"));
        let headers = sign_v4_headers(
            "PUT",
            &url,
            "us-east-1",
            "AKIA_MINIO",
            "secret-minio",
            b"ok",
            UNIX_EPOCH + Duration::from_secs(1_700_000_000),
        );
        assert!(headers.authorization.starts_with("AWS4-HMAC-SHA256 "));

        assert_eq!(encode_canonical_query(&[("uploads", "")]), "uploads=");
        assert_eq!(
            encode_canonical_query(&[("uploadId", "a b+c"), ("partNumber", "2")]),
            "partNumber=2&uploadId=a%20b%2Bc"
        );
        let mut qurl = url.clone();
        qurl.set_query(Some(&encode_canonical_query(&[("uploads", ""), ("x", "a b")])));
        assert_eq!(qurl.query(), Some("uploads=&x=a%20b"));
    }
}
