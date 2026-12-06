// Browser -> real HTTP server -> private PostgreSQL -> loopback Telegram fixture.
use super::*;
use app::domains::telegram::deletion::{self, Mode};
use app::domains::transfers::durable::spool::CacheTick;
use sha2::{Digest, Sha256};
use std::path::Path;
use tokio::process::Command;

fn private_server(root: &Path, spool: &Path) -> std::io::Result<(HttpServerChild, std::net::SocketAddr)> {
    let reserved = std::net::TcpListener::bind("127.0.0.1:0")?;
    let address = reserved.local_addr()?;
    drop(reserved);
    // No repository .env, hot Vite server, real credentials or external queue.
    std::fs::create_dir(root.join("public"))?;
    std::os::unix::fs::symlink(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("public/build"),
        root.join("public/build"),
    )?;
    std::os::unix::fs::symlink(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("resources"),
        root.join("resources"),
    )?;
    let database = format!(
        "postgresql://roxifile_rust_test@localhost/roxi_storage_test?host={}/socket&port=5432",
        root.display()
    );
    let child = std::process::Command::new(env!("CARGO_BIN_EXE_roxifile-rust"))
        .current_dir(root)
        .env_clear()
        .args(["serve", "--host", "127.0.0.1", "--port", &address.port().to_string()])
        .env("APP_BASE_PATH", root)
        .env("APP_ENV", "testing")
        .env("APP_KEY", "base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=")
        .env("APP_URL", format!("http://{address}"))
        .env("DATABASE_URL", database)
        .env("DB_CONNECTION", "postgres")
        .env("DB_MAX_CONNECTIONS", "4")
        .env("DB_TIME_PRECISION", "6")
        .env("CACHE_STORE", "memory")
        .env("QUEUE_CONNECTION", "sync")
        .env("SESSION_DRIVER", "memory")
        .env("SESSION_SECURE_COOKIE", "false")
        .env("MAIL_MAILER", "log")
        .env("LOG_CHANNEL", "stderr")
        .env("OTEL_SDK_DISABLED", "true")
        .env("ROXIFILE_SPOOL_PATH", spool)
        .env("ROXIFILE_SPOOL_GLOBAL_LIMIT_BYTES", "67108864")
        .env("ROXIFILE_SPOOL_USER_LIMIT_BYTES", "67108864")
        .env("ROXIFILE_SPOOL_MIN_FREE_BYTES", "0")
        .env("ROXIFILE_TUS_PART_SIZE_BYTES", PART.to_string())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::inherit())
        .spawn()?;
    Ok((HttpServerChild(child), address))
}

#[cfg(not(feature = "grammers-client"))]
#[test]
#[ignore = "requires private PostgreSQL and Chromium; scripts/qa-crash-local.sh --file-manager-e2e"]
fn local_authenticated_file_manager_browser() {
    let root = crash_cluster_root();
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        let app = crash_app(&root);
        app.scope(async || verify_crash_cluster(&root).await).await.unwrap();
        app.command("migrate --force").await.assert_successful();
        app.scope(async || -> laravel::Result<()> {
            let user = User::factory().create().await?;
            let other = User::factory().create().await?;
            let owner = i64::try_from(user.id)?;
            let session = registry::create(owner,ConnectionKind::Personal).await?;
            db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=123456789,verified_home_dc=2,encrypted_snapshot='simulated-test-only' WHERE id={session}").update().await?;
            let path=root.join("guarded-spool");
            std::fs::create_dir(&path)?;
            std::fs::set_permissions(&path,std::fs::Permissions::from_mode(0o700))?;
            let limit=ByteCount::new(64*1024*1024)?;
            let spool=Spool::open(&path,limit,limit,ByteCount::ZERO)?;
            let total=2*PART+17;
            let source=payload(0,total);
            let fixture=root.join("browser-source.bin");
            std::fs::write(&fixture,&source)?;
            let (mut server,address)=private_server(&root,&path)?;
            wait_http_server(&mut server,address).await?;
            let mut browser=Command::new("node")
                .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/frontend/file-manager-e2e.mjs"))
                .env("ROXI_E2E_ROOT",&root)
                .env("ROXI_E2E_BASE",format!("http://{address}"))
                .env("ROXI_E2E_EMAIL",&user.email)
                .env("ROXI_E2E_OTHER",&other.email)
                .env("ROXI_E2E_SESSION",session.to_string())
                .kill_on_drop(true).spawn()?;
            let worker=async {
                // Ingress must originate from the real browser TUS requests.
                let id=tokio::time::timeout(Duration::from_secs(60),async {
                    loop {
                        if let Some(id)=db::query!("SELECT id FROM upload_transfers WHERE user_id={owner} AND ingress_bytes=total_bytes AND total_bytes>0").scalar::<i64>().await? {
                            return Ok::<_,laravel::Error>(durable::UploadId::from_db(id)?);
                        }
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                }).await??;
                let key=id.get();
                let b=provider::read(owner,id).await?.unwrap();
                assert_eq!(b.session_id,session);
                let sim=Simulator::start(b,Duration::ZERO,Fault::None).await?;
                assert_eq!(forward(&spool,&sim,b,2).await?,TickOutcome::ReadyToPublish);
                publication::publish_and_verify(&spool,&sim,b).await?;
                let row=db::query!("SELECT state,verified_digest,target_directory_id FROM upload_transfers WHERE id={key}").select_one().await?.unwrap();
                assert_eq!(row.try_get::<String>("state")?,"completed");
                assert_eq!(row.try_get::<Vec<u8>>("verified_digest")?,Sha256::digest(&source).as_slice());
                let folder=row.try_get::<i64>("target_directory_id")?;
                assert_eq!(db::query!("SELECT name FROM directories WHERE id={folder} AND user_id={owner}").scalar::<String>().await?.as_deref(),Some("Browser uploads"));
                assert_eq!(sim.sends(),3);
                assert_eq!(sim.publishes(),1);
                spool.request_verified_retirement(owner,id).await?;
                assert_eq!(spool.retire_spools().await?.cleaned,1);
                std::fs::write(root.join("browser-retired"),b"retired")?;
                let file_id=db::query!("SELECT id FROM files WHERE object_id={key} AND user_id={owner}").scalar::<i64>().await?.unwrap();
                let file_path=format!("/files/{file_id}/download");
                assert_eq!(http_request(address,"GET",&file_path,&[("Accept","application/json".into())],&[]).await?.status,401);
                let (foreign_cookies,_)=auth_via_http(address,&other.email,"password").await?;
                let foreign_headers=[("Cookie",cookie_header(&foreign_cookies)),("Accept","application/json".into())];
                assert_eq!(http_request(address,"GET",&file_path,&foreign_headers,&[]).await?.status,404);
                let foreign=http_request(address,"GET","/files/verified?trash=1&trash_scope=all",&foreign_headers,&[]).await?;
                assert_eq!(foreign.status,200);
                assert!(serde_json::from_slice::<serde_json::Value>(&foreign.body)?["data"].as_array().unwrap().is_empty());
                std::fs::write(root.join("browser-owner-isolation"),b"checked")?;
                // Only browser POST /download-status can create this request.
                tokio::time::timeout(Duration::from_secs(60),async {
                    loop {
                        if spool.cache_status(owner,key).await?.state=="queued" {break;}
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                    Ok::<_,laravel::Error>(())
                }).await??;
                assert_eq!(spool.fill_cache_parallel(&sim,b,3).await?,CacheTick::Ready);
                // Browser must purge both catalog entries before settlement.
                tokio::time::timeout(Duration::from_secs(60),async {
                    loop {
                        let pending=db::query!("SELECT state FROM storage_object_deletion_requests WHERE object_id={key} AND user_id={owner}").scalar::<String>().await?;
                        if pending.as_deref()==Some("pending") {break;}
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                    Ok::<_,laravel::Error>(())
                }).await??;
                assert_eq!(db::query!("SELECT count(*) FROM files WHERE object_id={key}").scalar::<i64>().await?,Some(0));
                assert_eq!(sim.deletes(),0);
                std::fs::write(root.join("browser-pending"),b"pending")?;
                Ok::<_,laravel::Error>((sim,b))
            };
            tokio::pin!(worker);
            let (sim,b)=tokio::select! {
                result=&mut worker=>result?,
                status=browser.wait()=>return Err(std::io::Error::other(format!("browser exited before worker completed: {}",status?)).into())
            };
            let status=tokio::time::timeout(Duration::from_secs(60),browser.wait()).await??;
            assert!(status.success(),"browser E2E failed: {status}");
            let key=b.transfer.get();
            assert_eq!(sim.publishes(),1);
            assert_eq!(sim.deletes(),0);
            deletion::settle(&spool,&sim,b,Mode::Dispatch).await?;
            assert_eq!(sim.deletes(),1);
            assert_eq!(spool.reconcile_download_cache_removals().await?,1);
            assert_eq!(app::domains::storage::actions::deletion::record_reclaimed().await?,1);
            assert_eq!(spool.audit_budget(owner).await?.owner_reserved_bytes,"0");
            assert_eq!(db::query!("SELECT state FROM storage_object_deletion_requests WHERE object_id={key}").scalar::<String>().await?.as_deref(),Some("reclaimed"));
            server.stop()?;
            println!("FILE_MANAGER_E2E_RESULT browser=true real_http=true private_postgres=true simulator=true upload_parts=3 publications=1 verified_download=true purge=true provider_deletes=1 reclaimed=true");
            Ok(())
        }).await.unwrap()
    });
}

#[test]
#[ignore = "requires private PostgreSQL and Chromium; scripts/qa-crash-local.sh --document-preview-e2e"]
fn local_authenticated_document_preview_browser() {
    local_preview_browser(false);
}

#[test]
#[ignore = "requires private PostgreSQL and Chromium; scripts/qa-crash-local.sh --media-preview-e2e"]
fn local_authenticated_media_preview_browser() {
    local_preview_browser(true);
}

fn local_preview_browser(media: bool) {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let root = crash_cluster_root();
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        let app=crash_app(&root);
        app.scope(async ||verify_crash_cluster(&root).await).await.unwrap();
        app.command("migrate --force").await.assert_successful();
        app.scope(async || -> laravel::Result<()> {
            let user=User::factory().create().await?;
            let other=User::factory().create().await?;
            let owner=i64::try_from(user.id)?;
            let session=registry::create(owner,ConnectionKind::Personal).await?;
            db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=123456789,verified_home_dc=2,encrypted_snapshot='simulated-test-only' WHERE id={session}").update().await?;
            let path=root.join("guarded-spool");
            std::fs::create_dir(&path)?;
            std::fs::set_permissions(&path,std::fs::Permissions::from_mode(0o700))?;
            let limit=ByteCount::new(64*1024*1024)?;
            let spool=Spool::open(&path,limit,limit,ByteCount::ZERO)?;
            let (mut server,address)=private_server(&root,&path)?;
            wait_http_server(&mut server,address).await?;
            let files=root.join("document-fixtures");
            std::fs::create_dir(&files)?;
            let generated=Command::new("node")
                .current_dir(env!("CARGO_MANIFEST_DIR"))
                .args(["--input-type=module","-e",if media {
                    r#"import {writeMediaFixtures} from './tests/frontend/media-fixture.mjs'; writeMediaFixtures(process.argv[1]);"#
                } else {
                    r#"import {documentCases} from './tests/frontend/document-fixture.ts'; import {writeFileSync} from 'node:fs'; import {join} from 'node:path'; for(const doc of documentCases) writeFileSync(join(process.argv[1],doc.name),doc.bytes);"#
                }])
                .arg(&files).status().await?;
            assert!(generated.success());
            let (cookies,csrf)=auth_via_http(address,&user.email,"password").await?;
            let cookie=cookie_header(&cookies);
            let mut fixtures=Vec::new();
            for entry in std::fs::read_dir(&files)? {
                let entry=entry?;
                let name=entry.file_name().into_string().unwrap();
                let bytes=std::fs::read(entry.path())?;
                assert!(!bytes.is_empty() && bytes.len()<=8*1024*1024);
                let created=http_request(address,"POST","/tus",&[
                    ("Tus-Resumable","1.0.0".into()),("Upload-Length",bytes.len().to_string()),
                    ("Roxifile-Telegram-Session",session.to_string()),
                    ("Upload-Metadata",format!("filename {}",STANDARD.encode(name.as_bytes()))),
                    ("X-CSRF-TOKEN",csrf.clone()),("Cookie",cookie.clone()),
                ],&[]).await?;
                assert_eq!(created.status,201);
                let location=created.header("location").unwrap().to_owned();
                let id=durable::tus_info(owner,location.rsplit('/').next().unwrap()).await?.id;
                let b=provider::read(owner,id).await?.unwrap();
                for (index,chunk) in bytes.chunks(PART).enumerate() {
                    let patched=http_request(address,"PATCH",&location,&[
                        ("Tus-Resumable","1.0.0".into()),("Upload-Offset",(index*PART).to_string()),
                        ("Content-Type","application/offset+octet-stream".into()),
                        ("X-CSRF-TOKEN",csrf.clone()),("Cookie",cookie.clone()),
                    ],chunk).await?;
                    assert_eq!(patched.status,204);
                }
                let sim=Simulator::start(b,Duration::ZERO,Fault::None).await?;
                assert_eq!(forward(&spool,&sim,b,2).await?,TickOutcome::ReadyToPublish);
                publication::publish_and_verify(&spool,&sim,b).await?;
                assert_eq!(sim.publishes(),1);
                let key=id.get();
                let file=db::query!("SELECT f.id,o.mime_type,o.sha256 FROM files f JOIN storage_objects o ON o.id=f.object_id WHERE f.object_id={key} AND f.user_id={owner}").select_one().await?.unwrap();
                let mime=if media {
                    match name.as_str() {
                        "Verified.png"=>"image/png",
                        "Verified.wav"=>"audio/wav",
                        "Verified.mp4"=>"application/mp4",
                        "Verified.pdf"|"Invalid.pdf"=>"application/pdf",
                        "Literal.html"|"Binary.txt"=>"application/octet-stream",
                        _=>panic!("unexpected media fixture"),
                    }
                } else {"application/zip"};
                assert_eq!(file.try_get::<String>("mime_type")?,mime);
                assert_eq!(file.try_get::<Vec<u8>>("sha256")?,Sha256::digest(&bytes).as_slice());
                let file_id=file.try_get::<i64>("id")?;
                let download=format!("/files/{file_id}/download?version=1");
                let headers=[("Cookie",cookie.clone()),("Accept","application/json".into())];
                let response=http_request(address,"GET",&download,&headers,&[]).await?;
                assert_eq!(response.status,200);
                assert_eq!(response.header("content-type"),Some("application/octet-stream"));
                assert_eq!(response.header("x-content-type-options"),Some("nosniff"));
                assert_eq!(response.header("cache-control"),Some("private, no-store"));
                assert!(response.header("content-disposition").unwrap().starts_with("attachment"));
                assert_eq!(response.body,bytes);
                let preview=format!("/files/{file_id}/preview?version=1");
                if media && mime!="application/octet-stream" {
                    let expected=if mime=="application/mp4" {"video/mp4"} else {mime};
                    let head=http_request(address,"HEAD",&preview,&headers,&[]).await?;
                    assert_eq!(head.status,200);
                    assert!(head.body.is_empty());
                    assert_eq!(head.header("content-type"),Some(expected));
                    assert_eq!(head.header("content-length"),Some(bytes.len().to_string().as_str()));
                    assert_eq!(head.header("content-disposition"),Some("inline"));
                    assert_eq!(head.header("x-content-type-options"),Some("nosniff"));
                    assert_eq!(head.header("cache-control"),Some("private, no-store"));
                    assert_eq!(head.header("cross-origin-resource-policy"),Some("same-origin"));
                    assert_eq!(head.header("referrer-policy"),Some("no-referrer"));
                    assert_eq!(head.header("x-frame-options"),Some("SAMEORIGIN"));
                    assert!(head.header("content-security-policy").unwrap().contains("sandbox; default-src 'none'"));
                    let full=http_request(address,"GET",&preview,&headers,&[]).await?;
                    assert_eq!(full.status,200);
                    assert_eq!(full.body,bytes);
                    if name=="Verified.mp4" {
                        // Cross verified-part boundary; exact byte ranges and invalid ranges.
                        let length=bytes.len();
                        assert!(length>PART+17);
                        for (value,start,end) in [
                            (format!("bytes={}-{}",PART-17,PART+16),PART-17,PART+17),
                            (format!("bytes={}-",length-23),length-23,length),
                            ("bytes=-31".into(),length-31,length),
                        ] {
                            let mut h=headers.to_vec();h.push(("Range",value));
                            let response=http_request(address,"GET",&preview,&h,&[]).await?;
                            assert_eq!(response.status,206);
                            assert_eq!(response.body,bytes[start..end]);
                            assert_eq!(response.header("content-range"),Some(format!("bytes {}-{}/{}",start,end-1,length).as_str()));
                        }
                        for value in [format!("bytes={length}-"),"bytes=0-1,4-5".into(),"bytes=2-1".into()] {
                            let mut h=headers.to_vec();h.push(("Range",value));
                            let response=http_request(address,"GET",&preview,&h,&[]).await?;
                            assert_eq!(response.status,416);
                            assert_eq!(response.header("content-range"),Some(format!("bytes */{length}").as_str()));
                        }
                        spool.request_verified_retirement(owner,id).await?;
                        assert_eq!(spool.retire_spools().await?.cleaned,1);
                        assert_eq!(spool.cache_status(owner,key).await?.state,"missing");
                        assert_eq!(http_request(address,"GET",&preview,&headers,&[]).await?.status,503);
                        assert_eq!(spool.cache_status(owner,key).await?.state,"missing");
                    }
                } else {
                    assert_eq!(http_request(address,"GET",&preview,&headers,&[]).await?.status,415);
                }
                if media && mime=="application/octet-stream" {
                    let text=http_request(address,"GET",&format!("/files/{file_id}/preview-text?version=1"),&headers,&[]).await?;
                    if name=="Literal.html" {
                        assert_eq!(text.status,200);
                        assert!(text.header("content-type").unwrap().starts_with("application/json"));
                        assert_eq!(serde_json::from_slice::<serde_json::Value>(&text.body)?["text"].as_str(),Some(std::str::from_utf8(&bytes)?));
                        assert_eq!(text.header("x-content-type-options"),Some("nosniff"));
                    } else {assert_eq!(text.status,415);}
                }
                assert_eq!(http_request(address,"GET",&preview,&[("Accept","application/json".into())],&[]).await?.status,401);
                assert_eq!(http_request(address,"GET",&download,&[("Accept","application/json".into())],&[]).await?.status,401);
                fixtures.push((name,file_id,b,sim));
            }
            assert_eq!(fixtures.len(),if media {7} else {15});
            let (foreign,_)=auth_via_http(address,&other.email,"password").await?;
            let headers=[("Cookie",cookie_header(&foreign)),("Accept","application/json".into())];
            for (_,id,_,_) in &fixtures {
                assert_eq!(http_request(address,"GET",&format!("/files/{id}/download"),&headers,&[]).await?.status,404);
                assert_eq!(http_request(address,"GET",&format!("/files/{id}/preview"),&headers,&[]).await?.status,404);
                assert_eq!(http_request(address,"GET",&format!("/files/{id}/preview-text"),&headers,&[]).await?.status,404);
            }
            let mut browser=Command::new("node")
                .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/frontend/file-manager-e2e.mjs"))
                .env("ROXI_E2E_ROOT",&root)
                .env("ROXI_E2E_BASE",format!("http://{address}"))
                .env("ROXI_E2E_EMAIL",&user.email)
                .env(if media {"ROXI_E2E_MEDIA"} else {"ROXI_E2E_DOCUMENTS"},"1")
                .kill_on_drop(true).spawn()?;
            if media {
                let (_,_,b,sim)=fixtures.iter().find(|(name,_,_,_)|name=="Verified.mp4").unwrap();
                let wait=async {
                    loop {
                        if spool.cache_status(owner,b.transfer.get()).await?.state=="queued" {break;}
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                    Ok::<_,laravel::Error>(())
                };
                tokio::select! {
                    result=tokio::time::timeout(Duration::from_secs(60),wait)=>result??,
                    status=browser.wait()=>return Err(std::io::Error::other(format!("media browser exited before explicit cache admission: {}",status?)).into()),
                }
                assert_eq!(spool.fill_cache_parallel(sim,*b,2).await?,CacheTick::Ready);
            }
            assert!(tokio::time::timeout(Duration::from_secs(90),browser.wait()).await??.success());
            for (name,_,b,sim) in &fixtures {
                assert_eq!(sim.publishes(),1);
                assert_eq!(sim.deletes(),0);
                assert_eq!(spool.cache_status(owner,b.transfer.get()).await?.state,if media && name=="Verified.mp4" {"ready"} else {"local"});
            }
            server.stop()?;
            if media {
                println!("MEDIA_PREVIEW_E2E_RESULT real_http=true private_postgres=true fixtures=7 rendered=5 rejected=2 explicit_cache=true cross_part_range=true seek=true owner_scoped=true");
            } else {
                println!("DOCUMENT_PREVIEW_E2E_RESULT real_http=true private_postgres=true verified_archives=15 rendered=6 rejected=9 no_inline_zip=true owner_scoped=true no_provider_writes=true");
            }
            Ok(())
        }).await.unwrap()
    });
}
