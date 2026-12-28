WITH RECURSIVE opts AS NOT MATERIALIZED (
    SELECT j, roxi_search_normalize(coalesce(j->>'q','')) AS q,
        replace(replace(replace(roxi_search_normalize(coalesce(j->>'q','')),'!','!!'),'%','!%'),'_','!_') AS pattern,
        CAST(j->>'directory' AS bigint) AS scope, coalesce(j->>'sort','updated') AS sort,
        coalesce(j->>'mode','contains') AS mode, coalesce(j->>'direction','desc')='asc' AS asc_order
    FROM (SELECT CAST($1 AS jsonb) AS j) p
), visible AS (
    SELECT id,parent_id,1 AS depth FROM directories WHERE user_id=$2 AND parent_id IS NULL AND deleted_at IS NULL
    UNION ALL SELECT d.id,d.parent_id,v.depth+1 FROM directories d JOIN visible v ON d.parent_id=v.id
    WHERE d.user_id=$2 AND d.deleted_at IS NULL AND v.depth<64
), scoped AS (
    SELECT v.id FROM visible v CROSS JOIN opts WHERE v.id=opts.scope
    UNION ALL SELECT v.id FROM visible v JOIN scoped s ON v.parent_id=s.id CROSS JOIN opts WHERE (opts.j->>'subtree')::boolean
), file_hits AS (
    SELECT f.id FROM files f CROSS JOIN opts
    WHERE f.user_id=$2 AND opts.q<>'' AND CASE opts.mode
        WHEN 'exact' THEN roxi_search_normalize(f.name)=opts.q
        WHEN 'prefix' THEN roxi_search_normalize(f.name) LIKE opts.pattern||'%' ESCAPE '!'
        WHEN 'fuzzy' THEN roxi_search_normalize(f.name) OPERATOR(public.%) opts.q
        WHEN 'fulltext' THEN to_tsvector('simple',roxi_search_normalize(f.name || ' ' || f.custom_metadata::text)) @@ plainto_tsquery('simple',opts.q)
        ELSE roxi_search_normalize(f.name) LIKE '%'||opts.pattern||'%' ESCAPE '!'
            OR roxi_search_normalize(f.custom_metadata::text) LIKE '%'||opts.pattern||'%' ESCAPE '!' END
    UNION
    SELECT f.id FROM storage_objects o JOIN files f ON f.object_id=o.id AND f.user_id=o.user_id CROSS JOIN opts
    WHERE o.user_id=$2 AND opts.q<>'' AND CASE opts.mode
        WHEN 'exact' THEN roxi_search_normalize(o.original_name)=opts.q
        WHEN 'prefix' THEN roxi_search_normalize(o.original_name) LIKE opts.pattern||'%' ESCAPE '!'
        WHEN 'fuzzy' THEN roxi_search_normalize(o.original_name) OPERATOR(public.%) opts.q
        WHEN 'fulltext' THEN to_tsvector('simple',roxi_search_normalize(o.original_name)) @@ plainto_tsquery('simple',opts.q)
        ELSE roxi_search_normalize(o.original_name) LIKE '%'||opts.pattern||'%' ESCAPE '!' END
), entries AS (
    SELECT f.id,'file'::text AS kind,f.name,o.original_name,f.directory_id,o.size_bytes,o.mime_type,
        f.created_at,f.updated_at,f.deleted_at IS NOT NULL AS trashed,f.custom_metadata,
        CASE WHEN b.transfer_id IS NOT NULL AND b.managed_generation IS NULL THEN b.session_id ELSE NULL END AS session_id,
        f.favorite,
        CASE WHEN sb.transfer_id IS NOT NULL THEN 's3'::text ELSE 'telegram'::text END AS provider
    FROM files f JOIN storage_objects o ON o.id=f.object_id AND o.user_id=f.user_id
    JOIN upload_transfers t ON t.id=o.id AND t.user_id=o.user_id
    LEFT JOIN telegram_transfer_routes b ON b.transfer_id=t.id AND b.user_id=t.user_id
    LEFT JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.service_owner_id AND s.telegram_account_id=b.account_id
    LEFT JOIN s3_upload_bindings sb ON sb.transfer_id=t.id AND sb.user_id=t.user_id
    LEFT JOIN s3_storage_connections sc ON sc.id=sb.s3_connection_id AND sc.user_id=sb.user_id
    CROSS JOIN opts
    WHERE f.user_id=$2 AND (opts.j->>'kind' IS NULL OR opts.j->>'kind'='file')
      AND ((b.transfer_id IS NOT NULL AND s.id IS NOT NULL) OR (sb.transfer_id IS NOT NULL AND sc.id IS NOT NULL))
      AND (opts.j->>'q' IS NULL OR f.id IN (SELECT id FROM file_hits))
      AND t.protected_header IS NULL AND t.protected_metadata IS NULL
      AND t.state='completed' AND t.total_bytes=o.size_bytes
      AND t.verified_bytes=o.size_bytes AND t.verified_digest=o.sha256 AND t.source_digest=o.sha256
      AND t.destination_verified_at=o.verified_at AND t.file_identifier IS NOT NULL
      AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id=o.id AND r.user_id=o.user_id)
    UNION ALL
    SELECT d.id,'directory'::text,d.name,NULL::text,d.parent_id,NULL::bigint,NULL::text,
        d.created_at,d.updated_at,d.deleted_at IS NOT NULL,NULL::jsonb,NULL::bigint,NULL::boolean,NULL::text
    FROM directories d CROSS JOIN opts
    WHERE d.user_id=$2 AND (opts.j->>'kind' IS NULL OR opts.j->>'kind'='directory')
      AND (opts.j->>'q' IS NULL OR (opts.q<>'' AND CASE opts.mode
        WHEN 'exact' THEN roxi_search_normalize(d.name)=opts.q
        WHEN 'prefix' THEN roxi_search_normalize(d.name) LIKE opts.pattern||'%' ESCAPE '!'
        WHEN 'fuzzy' THEN roxi_search_normalize(d.name) OPERATOR(public.%) opts.q
        WHEN 'fulltext' THEN to_tsvector('simple',roxi_search_normalize(d.name)) @@ plainto_tsquery('simple',opts.q)
        ELSE roxi_search_normalize(d.name) LIKE '%'||opts.pattern||'%' ESCAPE '!' END))
), entry_tags AS NOT MATERIALIZED (
    SELECT a.target_kind AS kind, a.target_id AS id, t.normalized_name AS term
    FROM discovery_tag_assignments a
    JOIN discovery_tags t ON t.id = a.tag_id AND t.user_id = a.user_id
    WHERE a.user_id = $2
    UNION
    SELECT a.target_kind AS kind, a.target_id AS id, al.normalized_alias AS term
    FROM discovery_tag_assignments a
    JOIN discovery_tag_aliases al ON al.tag_id = a.tag_id AND al.user_id = a.user_id
    WHERE a.user_id = $2
), tagged_entries AS NOT MATERIALIZED (
    SELECT e.*,
        CASE WHEN (opts.j->'tags' IS NOT NULL AND opts.j->'tags'<>'null'::jsonb)
               OR (opts.j->'exclude_tags' IS NOT NULL AND opts.j->'exclude_tags'<>'null'::jsonb)
               OR (opts.j->'conditions' IS NOT NULL AND opts.j->'conditions'<>'null'::jsonb)
        THEN COALESCE((
            SELECT jsonb_agg(DISTINCT term) FROM (
                SELECT et.term FROM entry_tags et WHERE et.kind = e.kind AND et.id = e.id
                UNION
                SELECT roxi_search_normalize(btrim(raw_tag)) AS term
                FROM regexp_split_to_table(COALESCE(e.custom_metadata->>'tags', ''), ',') AS raw_tag
                WHERE e.kind = 'file' AND btrim(raw_tag) <> ''
            ) terms WHERE term <> ''
        ), '[]'::jsonb)
        ELSE '[]'::jsonb END AS tags
    FROM entries e CROSS JOIN opts
), matching AS (
    SELECT e.*,CASE WHEN opts.sort='name' THEN roxi_search_normalize(e.name) ELSE '' END COLLATE "C" AS sk_text,
        CASE opts.sort WHEN 'size' THEN coalesce(e.size_bytes,-1)
          WHEN 'created' THEN (extract(epoch FROM e.created_at)*1000000)::bigint
          WHEN 'updated' THEN (extract(epoch FROM e.updated_at)*1000000)::bigint
          WHEN 'id' THEN e.id ELSE 0 END AS sk_num,opts.asc_order
    FROM tagged_entries e CROSS JOIN opts
    WHERE e.trashed=(opts.j->>'trash')::boolean
        AND (e.directory_id IS NULL OR EXISTS(SELECT 1 FROM visible v WHERE v.id=e.directory_id AND (e.kind='file' OR v.depth<64)))
        AND (opts.scope IS NULL OR EXISTS(SELECT 1 FROM scoped s WHERE s.id=e.directory_id))
        AND (opts.j->>'mime' IS NULL OR e.mime_type=opts.j->>'mime')
        AND (opts.j->>'extension' IS NULL OR
            (e.kind='file' AND e.name ~ '.+[.][^.]+$' AND roxi_search_normalize(regexp_replace(e.name,'^.*[.]',''))=roxi_search_normalize(opts.j->>'extension')))
        AND (opts.j->>'min_size' IS NULL OR e.size_bytes>=CAST(opts.j->>'min_size' AS bigint))
        AND (opts.j->>'max_size' IS NULL OR e.size_bytes<=CAST(opts.j->>'max_size' AS bigint))
        AND (opts.j->>'created_after' IS NULL OR e.created_at>=to_timestamp(CAST(opts.j->>'created_after' AS bigint)))
        AND (opts.j->>'created_before' IS NULL OR e.created_at<to_timestamp(CAST(opts.j->>'created_before' AS bigint)+1))
        AND (opts.j->>'updated_after' IS NULL OR e.updated_at>=to_timestamp(CAST(opts.j->>'updated_after' AS bigint)))
        AND (opts.j->>'updated_before' IS NULL OR e.updated_at<to_timestamp(CAST(opts.j->>'updated_before' AS bigint)+1))
        AND (opts.j->>'provider' IS NULL OR (e.kind='file' AND e.provider=opts.j->>'provider'))
        AND (opts.j->>'encryption' IS NULL OR e.kind='file')
        AND (opts.j->>'connection' IS NULL OR e.session_id=CAST(opts.j->>'connection' AS bigint))
        AND (opts.j->>'favorite' IS NULL OR e.favorite=CAST(opts.j->>'favorite' AS boolean))
        AND (opts.j->>'metadata_key' IS NULL OR e.custom_metadata @> jsonb_build_object(opts.j->>'metadata_key',opts.j->>'metadata_value'))
        AND (opts.j->>'description' IS NULL OR strpos(roxi_search_normalize(e.custom_metadata->>'description'),roxi_search_normalize(opts.j->>'description'))>0)
        AND (opts.j->'tags' IS NULL OR opts.j->'tags'='null'::jsonb OR CASE coalesce(opts.j->>'tag_mode','all')
            WHEN 'any' THEN EXISTS(SELECT 1 FROM jsonb_array_elements_text(opts.j->'tags') t WHERE e.tags ? roxi_search_normalize(t))
            ELSE NOT EXISTS(SELECT 1 FROM jsonb_array_elements_text(opts.j->'tags') t WHERE NOT (e.tags ? roxi_search_normalize(t))) END)
        AND (opts.j->'exclude_tags' IS NULL OR opts.j->'exclude_tags'='null'::jsonb OR NOT EXISTS(SELECT 1 FROM jsonb_array_elements_text(opts.j->'exclude_tags') t WHERE e.tags ? roxi_search_normalize(t)))
        AND (opts.j->'conditions' IS NULL OR opts.j->'conditions'='null'::jsonb OR roxi_search_rule(opts.j->'conditions',jsonb_build_object(
            'name',e.name,'original_name',e.original_name,'kind',e.kind,'mime',e.mime_type,
            'description',e.custom_metadata->>'description','metadata',e.custom_metadata,'tags',e.tags,
            'provider',e.provider,
            'extension',CASE WHEN e.kind='file' AND e.name ~ '.+[.][^.]+$' THEN regexp_replace(e.name,'^.*[.]','') END,
            'size',e.size_bytes,'created',floor(extract(epoch FROM e.created_at))::bigint,
            'updated',floor(extract(epoch FROM e.updated_at))::bigint
        )))
) SELECT id,kind,name,original_name,directory_id,size_bytes,mime_type,
      floor(extract(epoch FROM created_at))::bigint AS created, floor(extract(epoch FROM updated_at))::bigint AS updated,trashed,sk_text,sk_num
FROM matching WHERE NOT $3
      OR (asc_order AND (sk_text,sk_num,kind,id)>(CAST($4 AS text) COLLATE "C",$5,$6,$7))
      OR (NOT asc_order AND (sk_text,sk_num,kind,id)<(CAST($4 AS text) COLLATE "C",$5,$6,$7))
ORDER BY CASE WHEN asc_order THEN sk_text END ASC,CASE WHEN NOT asc_order THEN sk_text END DESC,
      CASE WHEN asc_order THEN sk_num END ASC,CASE WHEN NOT asc_order THEN sk_num END DESC,
      CASE WHEN asc_order THEN kind END ASC,CASE WHEN NOT asc_order THEN kind END DESC,
      CASE WHEN asc_order THEN id END ASC,CASE WHEN NOT asc_order THEN id END DESC LIMIT 51
