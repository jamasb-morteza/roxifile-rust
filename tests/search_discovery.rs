use app::models::User;
use laravel::db::sqlx::{Postgres, Row};
use laravel::{db, testing::prelude::*};
use serde_json::{Value, json};

fn url(spec: Value, cursor: Option<&str>) -> String {
    let mut query = url::form_urlencoded::Serializer::new(String::new());
    query.append_pair("spec", &spec.to_string());
    if let Some(cursor) = cursor {
        query.append_pair("cursor", cursor);
    }
    format!("/search/results?{}", query.finish())
}
async fn folder(owner: i64, parent: Option<i64>, name: &str) -> laravel::Result<i64> {
    db::query!("INSERT INTO directories(user_id,parent_id,name) VALUES({owner},{parent},{name}) RETURNING id")
        .insert_returning()
        .await?
        .unwrap()
        .try_get("id")
}
async fn file(owner: i64, parent: Option<i64>, name: &str) -> laravel::Result<i64> {
    let session=db::query!("INSERT INTO telegram_sessions(user_id,kind,state,telegram_account_id,encrypted_snapshot) VALUES({owner},'personal','authorized',{owner},'synthetic') RETURNING id").insert_returning().await?.unwrap().try_get::<i64>("id")?;
    let transfer=db::query!("INSERT INTO upload_transfers(user_id,total_bytes,ingress_bytes,confirmed_bytes,part_size,part_count,window_width,state,publication_key,destination_key,source_digest,verified_digest,verified_bytes,destination_verified_at,file_identifier)
       VALUES({owner},12,12,12,12,1,1,'completed','search-fixture-'||CAST({owner} AS text),'synthetic',decode(repeat('00',32),'hex'),decode(repeat('00',32),'hex'),12,clock_timestamp(),'synthetic') RETURNING id").insert_returning().await?.unwrap().try_get::<i64>("id")?;
    db::query!("INSERT INTO telegram_upload_bindings(transfer_id,user_id,session_id,account_id,dc_id) VALUES({transfer},{owner},{session},{owner},2)").insert().await?;
    db::query!("INSERT INTO storage_objects(id,user_id,original_name,size_bytes,sha256,verified_at,mime_type) SELECT id,user_id,'Original Report.PDF',total_bytes,verified_digest,destination_verified_at,'application/pdf' FROM upload_transfers WHERE id={transfer}").insert().await?;
    db::query!("INSERT INTO files(user_id,object_id,directory_id,name,custom_metadata) VALUES({owner},{transfer},{parent},{name},jsonb_build_object('description','گزارش سالانه','project','alpha')) RETURNING id").insert_returning().await?.unwrap().try_get("id")
}
#[test]
#[ignore = "Use scripts/qa-search-local.sh: private PostgreSQL only"]
fn private_search_discovery() {
    let root =
        std::path::PathBuf::from(std::env::var_os("ROXI_SEARCH_CLUSTER_ROOT").expect("Use scripts/qa-search-local.sh"));
    assert_eq!(root.parent(), Some(std::path::Path::new("/tmp")));
    assert!(
        root.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("roxifile-search-")
    );
    assert!(root.join("socket/.s.PGSQL.5432").exists());
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async{
        let app=app::configure().for_testing(env!("CARGO_MANIFEST_DIR")).with_env("DATABASE_URL",format!("postgresql://roxifile_rust_test@localhost/roxi_storage_test?host={}/socket&port=5432",root.display())).with_envs([("DB_READ_HOSTS",""),("DB_WRITE_URL","")]).create();
        app.scope(async || -> laravel::Result<()> {
            let socket=db::query!("SELECT current_setting('unix_socket_directories')").scalar::<String>().await?.unwrap();
            assert_eq!(socket,root.join("socket").to_string_lossy());
            assert_eq!(db::query!("SELECT current_database()").scalar::<String>().await?.unwrap(),"roxi_storage_test");
            Ok(())
        }).await.unwrap();
        app.command("migrate --force").await.assert_successful();
        app.scope(async || -> laravel::Result<()> {
            let user=User::factory().create().await?;
            let other=User::factory().create().await?;
            let owner=i64::try_from(user.id).unwrap();
            let foreign=i64::try_from(other.id).unwrap();
            let parent=folder(owner,None,"Archive").await?;
            let child=folder(owner,Some(parent),"كیفیت ۱۲۳").await?;
            let id=file(owner,Some(child),"Renamed.PDF").await?;
            let other_folder=folder(foreign,None,"Renamed.PDF").await?;
            db::query!("UPDATE files SET favorite=true WHERE id={id}").update().await?;
            let _other_file=file(foreign,Some(other_folder),"Renamed.PDF").await?;
            let query=|spec:Value|url(spec,None);
            let result=app.get(query(json!({"q":"کیفیت 123","mode":"exact"}))).acting_as(&user).await;
            result.assert_ok().assert_json_count_at("data",1).assert_json_path("data.0.id",child.to_string());
            app.get(query(json!({"q":"original report","mode":"prefix","kind":"file","mime":"application/pdf","extension":"pdf","min_size":12,"max_size":12,"directory":parent,"subtree":true,"metadata_key":"project","metadata_value":"alpha"}))).acting_as(&user).await.assert_ok().assert_json_count_at("data",1).assert_json_path("data.0.id",id.to_string());
            app.get(query(json!({"q":"گزارش","mode":"fulltext"}))).acting_as(&user).await.assert_ok().assert_json_count_at("data",1);
            app.get(query(json!({"q":"Renamd.PDF","mode":"fuzzy"}))).acting_as(&user).await.assert_ok().assert_json_count_at("data",1);
            app.get(query(json!({"favorite":true,"conditions":{"op":"all","rules":[{"op":"range","field":"size","min":12,"max":12},{"op":"any","rules":[{"op":"text","field":"name","mode":"prefix","value":"Original"},{"op":"metadata","key":"project","value":"does-not-match"}]}]}}))).acting_as(&user).await.assert_ok().assert_json_count_at("data",1);
            app.get(query(json!({"favorite":false}))).acting_as(&user).await.assert_ok().assert_json_count_at("data",0);
            let session_id=db::query!("SELECT id FROM telegram_sessions WHERE user_id={owner}").scalar::<i64>().await?.unwrap();
            let foreign_session=db::query!("SELECT id FROM telegram_sessions WHERE user_id={foreign}").scalar::<i64>().await?.unwrap();
            let created=db::query!("SELECT floor(extract(epoch FROM created_at))::bigint FROM files WHERE id={id}").scalar::<i64>().await?.unwrap();
            app.get(query(json!({"kind":"file","provider":"telegram","connection":session_id,"encryption":"not_managed","created_after":created,"created_before":created,"updated_after":created}))).acting_as(&user).await.assert_ok().assert_json_count_at("data",1);
            app.get(query(json!({"connection":foreign_session}))).acting_as(&user).await.assert_ok().assert_json_count_at("data",0);
            app.get(query(json!({"kind":"file","created_before":created-1}))).acting_as(&user).await.assert_ok().assert_json_count_at("data",0);
            app.get(query(json!({"encryption":"contents_and_metadata"}))).acting_as(&user).await.assert_status(422);
            app.get(query(json!({"q":"Renamed"}))).header("Accept","application/json").await.assert_status(401);
            app.get(query(json!({"conditions":{"op":"all","rules":[]}}))).acting_as(&user).await.assert_status(422);
            app.get(query(json!({"conditions":{"op":"text","field":"sql","mode":"exact","value":"SELECT 1"}}))).acting_as(&user).await.assert_status(422);
            app.get(query(json!({"q":"%' OR 1=1 --"}))).acting_as(&user).await.assert_ok().assert_json_count_at("data",0);
            let literal=folder(owner,None,"literal_%!").await?;
            app.get(query(json!({"q":"_%!"}))).acting_as(&user).await.assert_ok().assert_json_count_at("data",1).assert_json_path("data.0.id",literal.to_string());
            app.get(query(json!({"directory":other_folder,"subtree":true}))).acting_as(&user).await.assert_ok().assert_json_count_at("data",0);
            app.get(query(json!({"sort":"name; DROP TABLE files"}))).acting_as(&user).await.assert_status(422);
            app.get(query(json!({"min_size":15,"max_size":12}))).acting_as(&user).await.assert_status(422);
            db::query!("UPDATE directories SET deleted_at=clock_timestamp() WHERE id={parent}").update().await?;
            app.get(query(json!({"q":"Renamed"}))).acting_as(&user).await.assert_ok().assert_json_count_at("data",0);
            app.get(query(json!({"q":"کیفیت","trash":true}))).acting_as(&user).await.assert_ok().assert_json_count_at("data",0);
            db::query!("UPDATE directories SET deleted_at=NULL WHERE id={parent}").update().await?;
            db::query!("UPDATE files SET name='Updated.txt',custom_metadata=jsonb_build_object('project','beta') WHERE id={id}").update().await?;
            app.get(query(json!({"q":"Updated","metadata_key":"project","metadata_value":"beta"}))).acting_as(&user).await.assert_ok().assert_json_count_at("data",1);
            app.get(query(json!({"q":"Renamed"}))).acting_as(&user).await.assert_ok().assert_json_count_at("data",0);
            db::query!("UPDATE files SET deleted_at=clock_timestamp() WHERE id={id}").update().await?;
            app.get(query(json!({"q":"Updated","trash":true}))).acting_as(&user).await.assert_ok().assert_json_count_at("data",1);
            db::query!("UPDATE files SET deleted_at=NULL WHERE id={id}").update().await?;
            app.get(query(json!({"q":"Updated"}))).acting_as(&user).await.assert_ok().assert_json_count_at("data",1);
            db::query!("INSERT INTO directories(user_id,name) SELECT {owner},'Page-'||n FROM generate_series(1,101) n").insert().await?;
            let spec=json!({"q":"Page-","kind":"directory","sort":"name","direction":"asc"});
            let mut cursor=None;
            let mut seen=std::collections::BTreeSet::new();
            for expected in [50,50,1] {
                let response=app.get(url(spec.clone(),cursor.as_deref())).acting_as(&user).await;
                response.assert_ok().assert_json_count_at("data",expected);
                for row in response.json()["data"].as_array().unwrap(){assert!(seen.insert(row["id"].as_str().unwrap().to_owned()));}
                cursor=response.json()["next_cursor"].as_str().map(str::to_owned);
                if let Some(ref token)=cursor {
                    app.get(url(json!({"q":"different"}),Some(token))).acting_as(&user).await.assert_status(422);
                    app.get(url(spec.clone(),Some(token))).acting_as(&other).await.assert_status(422);
                }
            }
            assert_eq!(seen.len(),101);
            assert!(cursor.is_none());
            app.post("/search/saved").acting_as(&user).json(json!({"name":"Reports","kind":"smart_folder","definition":"{\"version\":1,\"q\":\"Updated\"}"})).await.assert_ok();
            let saved=app.get("/search/saved").acting_as(&user).await;
            saved.assert_ok().assert_json_count(1);
            let saved_id=saved.json()[0]["id"].as_str().unwrap().to_owned();
            app.get("/search/saved").acting_as(&other).await.assert_ok().assert_json_count(0);
            app.get(format!("/search/saved/{saved_id}/results")).acting_as(&user).await.assert_ok().assert_json_count_at("data",1);
            app.get(format!("/search/saved/{saved_id}/results")).acting_as(&other).await.assert_not_found();
            app.patch(format!("/search/saved/{saved_id}")).acting_as(&other).json(json!({"name":"Other","kind":"search","definition":"{}"})).await.assert_not_found();
            app.patch(format!("/search/saved/{saved_id}")).acting_as(&user).json(json!({"name":"Renamed smart folder","kind":"smart_folder","definition":"{\"q\":\"Archive\"}"})).await.assert_ok();
            app.get(format!("/search/saved/{saved_id}/results")).acting_as(&user).await.assert_ok().assert_json_count_at("data",0);
            app.delete(format!("/search/saved/{saved_id}")).acting_as(&other).await.assert_not_found();
            app.delete(format!("/search/saved/{saved_id}")).acting_as(&user).await.assert_ok();

            let copy=db::query!("INSERT INTO files(user_id,object_id,directory_id,name,custom_metadata) SELECT user_id,object_id,directory_id,'Copy only.txt',jsonb_build_object('project','copy') FROM files WHERE id={id} RETURNING id").insert_returning().await?.unwrap().try_get::<i64>("id")?;
            app.get(query(json!({"q":"Copy only","metadata_key":"project","metadata_value":"copy"}))).acting_as(&user).await.assert_ok().assert_json_count_at("data",1);
            db::query!("UPDATE files SET directory_id=NULL WHERE id={copy}").update().await?;
            app.get(query(json!({"q":"Copy only","directory":parent,"subtree":true}))).acting_as(&user).await.assert_ok().assert_json_count_at("data",0);
            app.get(query(json!({"q":"Copy only"}))).acting_as(&user).await.assert_ok().assert_json_count_at("data",1);
            db::query!("INSERT INTO files(user_id,object_id,name,custom_metadata) SELECT f.user_id,f.object_id,'Synthetic file '||n||md5(n::text),jsonb_build_object('project','synthetic') FROM files f CROSS JOIN generate_series(1,5000) n WHERE f.id={id}").insert().await?;
            db::query!("DELETE FROM files WHERE id={id}").delete().await?;
            app.get(query(json!({"q":"Updated"}))).acting_as(&user).await.assert_ok().assert_json_count_at("data",0);
            // Bounded synthetic workload and actual planner evidence; no planner overrides.
            db::query!("INSERT INTO directories(user_id,name) SELECT {owner},'Synthetic document '||n||md5(n::text) FROM generate_series(1,10000) n").insert().await?;
            db::query!("VACUUM (ANALYZE) directories").statement().await?;
            db::query!("VACUUM (ANALYZE) files").statement().await?;
            let rows=db::query!("EXPLAIN (ANALYZE,BUFFERS) SELECT id FROM directories WHERE user_id={owner} AND roxi_search_normalize(name) LIKE '%synthetic document 9876%' LIMIT 51").select().await?;
            println!("DIRECT TRIGRAM PLAN:");
            for row in rows {println!("{}",row.try_get::<String>("QUERY PLAN")?);}
            for (kind,q) in [("directory","synthetic document 9876"),("file","synthetic file 4321")] {
                let spec=json!({"version":1,"q":q,"kind":kind,"trash":false,"subtree":false,"sort":"name","direction":"asc"}).to_string();
                let rows=db::default_connection_for::<Postgres>()?.query(concat!("EXPLAIN (ANALYZE, BUFFERS) ",include_str!("../src/domains/discovery/queries/search.sql")))
                    .bind(spec).bind(owner).bind(false).bind("").bind(0_i64).bind("").bind(0_i64).select().await?;
                println!("END-TO-END {kind} PLAN:");
                for row in rows {println!("{}",row.try_get::<String,_>("QUERY PLAN")?);}
            }
            Ok(())
        }).await.unwrap();
    });
}
