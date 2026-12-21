//! An explicit user grant to requeue a provably retryable paused transfer.
//! No RPC, generation change, ACK deletion or automatic budget replenishment.
use super::*;

impl Spool {
    pub async fn manual_retry(&self, user: i64, id: UploadId, expected_fence: i64) -> laravel::Result<()> {
        self.retirement_root_matches().await?;
        let id = id.get();
        let identity = self.root_identity.as_str();
        let row = db::query!(
            "SELECT total_bytes,ingress_bytes,confirmed_bytes,generation,part_size,part_count,window_width,
            spool_key::text AS spool_key,provider_upload_id FROM upload_transfers
            WHERE id={id} AND user_id={user} AND state='paused' AND fence={expected_fence} AND manual_retry_fence=fence
            AND retry_class IN ('network','proxy','temporary_provider','rate_limited')
            AND tus_enabled AND tus_terminated_at IS NULL AND ingress_integrity='verified'
            AND (ingress_bytes=total_bytes OR (ingress_bytes>0 AND ingress_bytes<total_bytes
                AND ingress_bytes%part_size=0 AND tus_expires_at>clock_timestamp()
                AND EXISTS(SELECT 1 FROM storage_provider_transfers c
                    WHERE c.telegram_upload_id=upload_transfers.id AND c.user_id=upload_transfers.user_id
                    AND c.status='in_progress' AND c.destination_kind='telegram'
                    AND (c.source_kind,c.operation) IN (('mesh','copy'),('telegram','migrate'))
                    AND c.bytes_total=upload_transfers.total_bytes
                    AND c.bytes_transferred=upload_transfers.ingress_bytes)))
            AND total_bytes>0 AND lease_owner IS NULL AND ingress_lease_owner IS NULL AND publication_key IS NULL
            AND spool_state='retained' AND spool_key IS NOT NULL AND provider_upload_id IS NOT NULL
            AND (retry_at IS NULL OR retry_at<=clock_timestamp())
            AND EXISTS(SELECT 1 FROM upload_spool_budget WHERE singleton AND root_identity={identity})"
        )
        .select_one()
        .await?
        .ok_or(DurableError::NotOwned)?;
        let p = progress(&row)?;
        let (plan, cursor, _) = geometry(&row, p)?;
        let cursor = i64::from(cursor);
        let total = p.total.to_db();
        let ingress = p.ingress.to_db();
        let committed_parts = plan.cursor(p.ingress)? as usize;
        let confirmed = p.confirmed.to_db();
        let generation = p.generation.get() as i64;
        let key: String = row.try_get("spool_key")?;
        let provider_id: String = row.try_get("provider_upload_id")?;
        let guard = self.guard(&key).await?;
        let binding = crate::domains::telegram::provider::read(user, UploadId::from_db(id)?)
            .await?
            .ok_or(DurableError::NotOwned)?;
        let session = binding.session_id;
        let session_owner = crate::domains::telegram::provider::service_owner(binding).await?;
        let account = binding.account_id;
        let dc = binding.dc_id;
        crate::domains::telegram::provider::check_scope(user, binding.transfer, &binding.scope()).await?;
        crate::domains::telegram::rpc::ensure_ready(session_owner, session).await?;
        let source=db::query!("SELECT part_index,start_byte,end_byte,digest FROM upload_source_part_digests WHERE transfer_id={id} ORDER BY part_index LIMIT 4001").select().await?;
        if source.len() != committed_parts || source.len() > 4000 {
            return Err(SpoolError::Corrupt.into());
        }
        let mut digests = Vec::with_capacity(source.len());
        for (index, row) in source.into_iter().enumerate() {
            let range = plan.part(PartIndex::new(index as u32))?;
            if row.try_get::<i64>("part_index")? != index as i64
                || row.try_get::<i64>("start_byte")? != range.start().to_db()
                || row.try_get::<i64>("end_byte")? != range.end().to_db()
                || range.len() > MAX_CHUNK as u64
            {
                return Err(SpoolError::Corrupt.into());
            }
            digests.push((
                range.len() as usize,
                <[u8; 32]>::try_from(row.try_get::<Vec<u8>>("digest")?).map_err(|_| SpoolError::Corrupt)?,
            ));
        }
        let root = self.root.clone();
        let io_key = key.clone();
        let io_guard = guard.clone();
        tokio::task::spawn_blocking(move || -> laravel::Result<()> {
            let _guard = io_guard;
            let mut file = open_private(&root, &key_name(&io_key, "data")?, false)?;
            if file.metadata()?.len() != p.ingress.get() {
                return Err(SpoolError::MissingBytes.into());
            }
            let mut buf = vec![0; MAX_CHUNK];
            for (len, digest) in digests {
                file.read_exact(&mut buf[..len])?;
                if Sha256::digest(&buf[..len]).as_slice() != digest {
                    return Err(SpoolError::Corrupt.into());
                }
            }
            Ok(())
        })
        .await?
        .map_err(classify_disk_io)?;
        // Lock transfer before session, matching forwarding's lock order.
        // Recheck the exact snapshot and immutable evidence after local I/O.
        db::transaction(async |_| {
            let row=db::query!("SELECT id FROM upload_transfers WHERE id={id} AND user_id={user}
                AND state='paused' AND fence={expected_fence} AND manual_retry_fence=fence AND generation={generation}
                AND provider_upload_id={provider_id} AND spool_key::text={key} AND spool_state='retained'
                AND retry_class IN ('network','proxy','temporary_provider','rate_limited')
                AND tus_enabled AND tus_terminated_at IS NULL AND ingress_integrity='verified' AND ingress_bytes={ingress}
                AND (ingress_bytes=total_bytes OR (ingress_bytes>0 AND ingress_bytes<total_bytes
                    AND ingress_bytes%part_size=0 AND tus_expires_at>clock_timestamp()
                    AND EXISTS(SELECT 1 FROM storage_provider_transfers c
                        WHERE c.telegram_upload_id=upload_transfers.id AND c.user_id=upload_transfers.user_id
                        AND c.status='in_progress' AND c.destination_kind='telegram'
                        AND (c.source_kind,c.operation) IN (('mesh','copy'),('telegram','migrate'))
                        AND c.bytes_total=upload_transfers.total_bytes
                        AND c.bytes_transferred=upload_transfers.ingress_bytes)))
                AND total_bytes={total} AND confirmed_bytes={confirmed}
                AND lease_owner IS NULL AND ingress_lease_owner IS NULL AND publication_key IS NULL
                AND (retry_at IS NULL OR retry_at<=clock_timestamp()) FOR UPDATE").select_one().await?;
            if row.is_none(){return Err(DurableError::NotOwned.into());}
            let ready=db::query!("SELECT s.id FROM telegram_sessions s JOIN telegram_proxies r ON r.id=(SELECT e.proxy_id FROM telegram_session_enabled_proxies e WHERE e.session_id=s.id AND e.user_id=s.user_id ORDER BY e.position LIMIT 1) AND r.user_id=s.user_id AND r.enabled
                JOIN telegram_transfer_routes b ON b.session_id=s.id AND b.service_owner_id=s.user_id AND b.account_id=s.telegram_account_id AND b.dc_id=s.verified_home_dc
                WHERE s.id={session} AND s.user_id={session_owner} AND s.telegram_account_id={account} AND s.verified_home_dc={dc}
                AND b.transfer_id={id} AND b.available AND s.state='authorized' AND s.kind IN ('personal','bot') AND (s.kind='personal' OR b.destination IN ('channel','group')) AND s.owner_token IS NULL
                AND s.invalid_session_at IS NULL AND s.authentication_required_at IS NULL AND s.dc_migration_required_at IS NULL
                AND (s.flood_until IS NULL OR s.flood_until<=clock_timestamp()) FOR SHARE OF s,r").select_one().await?;
            if ready.is_none(){return Err(DurableError::NotOwned.into());}
            let valid=db::query!("SELECT NOT EXISTS(SELECT 1 FROM upload_transfer_parts p LEFT JOIN upload_source_part_digests d ON d.transfer_id=p.transfer_id AND d.part_index=p.part_index
                WHERE p.transfer_id={id} AND p.generation={generation} AND (d.part_index IS NULL OR d.digest<>p.digest OR d.start_byte<>p.start_byte OR d.end_byte<>p.end_byte))
                AND EXISTS(SELECT 1 FROM upload_provider_generations g WHERE g.transfer_id={id} AND g.generation={generation} AND g.provider_upload_id={provider_id})
                AND (SELECT count(*) FROM upload_transfer_parts p WHERE p.transfer_id={id} AND p.generation={generation} AND p.part_index<{cursor} AND p.acknowledged_at IS NOT NULL)={cursor}
                AND NOT EXISTS(SELECT 1 FROM upload_transfer_parts p WHERE p.transfer_id={id} AND p.generation={generation} AND p.part_index={cursor} AND p.acknowledged_at IS NOT NULL)").scalar::<bool>().await?;
            if valid!=Some(true){return Err(DurableError::CorruptCheckpoint.into());}
            if has_unknown_claim(id,generation).await? {return Err(DurableError::ClaimConflict.into());}
            let updated=db::query!("UPDATE upload_transfers SET state='queued',manual_retry_fence=NULL,fence=fence+1,retry_at=NULL,updated_at=clock_timestamp()
                WHERE id={id} AND user_id={user} AND fence={expected_fence} AND state='paused' AND manual_retry_fence=fence").update().await?;
            if updated!=1{return Err(DurableError::NotOwned.into());}
            Ok(())
        }).await?;
        drop(guard);
        Ok(())
    }
}
