use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "CREATE INDEX files_discovery_metadata_text_trgm ON files USING gin (roxi_search_normalize(custom_metadata::text) public.gin_trgm_ops)",
        "CREATE INDEX objects_discovery_text_gin ON storage_objects USING gin (to_tsvector('simple',roxi_search_normalize(original_name)))",
        "CREATE INDEX directories_discovery_text_gin ON directories USING gin (to_tsvector('simple',roxi_search_normalize(name)))",
        "CREATE FUNCTION roxi_search_rule(rule jsonb, entry jsonb) RETURNS boolean
        LANGUAGE plpgsql IMMUTABLE STRICT PARALLEL SAFE AS $$
        DECLARE field_name text; needle text; candidate text; other_name text; n bigint;
        BEGIN
            CASE rule->>'op'
            WHEN 'all' THEN
                RETURN NOT EXISTS(SELECT 1 FROM jsonb_array_elements(rule->'rules') r WHERE NOT roxi_search_rule(r,entry));
            WHEN 'any' THEN
                RETURN EXISTS(SELECT 1 FROM jsonb_array_elements(rule->'rules') r WHERE roxi_search_rule(r,entry));
            WHEN 'metadata' THEN
                RETURN coalesce((entry->'metadata') @> jsonb_build_object(rule->>'key',rule->>'value'),false);
            WHEN 'range' THEN
                n := CAST(entry->>(rule->>'field') AS bigint);
                RETURN n IS NOT NULL AND (rule->>'min' IS NULL OR n>=CAST(rule->>'min' AS bigint))
                    AND (rule->>'max' IS NULL OR n<=CAST(rule->>'max' AS bigint));
            WHEN 'text' THEN
                field_name := rule->>'field';
                needle := roxi_search_normalize(rule->>'value');
                candidate := roxi_search_normalize(entry->>field_name);
                other_name := CASE WHEN field_name='name' THEN roxi_search_normalize(entry->>'original_name') END;
                IF needle IS NULL OR needle='' THEN RETURN false; END IF;
                CASE rule->>'mode'
                WHEN 'exact' THEN RETURN coalesce(candidate=needle OR other_name=needle,false);
                WHEN 'prefix' THEN RETURN coalesce(starts_with(candidate,needle) OR starts_with(other_name,needle),false);
                WHEN 'contains' THEN RETURN coalesce(strpos(candidate,needle)>0 OR strpos(other_name,needle)>0,false);
                ELSE RETURN false;
                END CASE;
            ELSE RETURN false;
            END CASE;
        END $$",
    ] { tx.query(sql).statement().await?; }
    Ok(())
}
