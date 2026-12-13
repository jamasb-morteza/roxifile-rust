# RoxiFile Mesh — self-hosted relay (opt-in Linux)

The Laravel Rust application remains the metadata and authorization control plane. The native relay forwards encrypted Iroh transport packets; it does not store files or receive application bearer tokens. Direct QUIC is preferred by Iroh when reachable. Relay usage consumes bandwidth on the relay host. This implementation is locally validated, not WAN-qualified or automatically deployed.

## Build

```bash
cargo build --locked --release -p roxifile-mesh-agent --features iroh-transport,iroh-relay-server --bins
```

This produces `target/release/roxifile-mesh-agent` and `target/release/roxifile-mesh-relay`. Normal builds remain relay-free and Android has no Iroh feature.

## Enroll devices and configure TLS

Use existing pairing and root grants. Obtain the public Iroh endpoint IDs from an initial direct QUIC-enabled agent heartbeat (no relay required). Each device has a persistent private key beside its agent config. Copy **only the public endpoint IDs** to the operator-managed allowlist, one ID per line. Blank lines and lines beginning with `#` are ignored. Do not copy the agents' private key files or application tokens to the relay.

Choose your own HTTPS origin, a certificate chain valid for that origin and its protected private key. Use a dedicated unprivileged service account with read access to these files and the allowlist. Example paths and hostname below are placeholders; configure the actual deployment before use.

```bash
./target/release/roxifile-mesh-relay \
  --public-url https://relay.example.test:8443/ \
  --allowlist /etc/roxifile/relay/allowed-endpoints.txt \
  --http-bind 127.0.0.1:8080 \
  --https-bind 0.0.0.0:8443 \
  --cert /etc/roxifile/relay/fullchain.pem \
  --key /etc/roxifile/relay/privkey.pem \
  --qad-bind 0.0.0.0:7842 \
  --bytes-per-second 8388608
```

The relay requires authenticated Iroh protocol v3 and denies unknown endpoint identities. Default ingress limit is 8 MiB/s per client connection, not a global host capacity limit. HTTP binding is loopback-only; outside loopback, clients must use HTTPS. Optional UDP 7842 provides QUIC address discovery. Only expose the intended TLS TCP port and optional QAD UDP port using your normal deployment/firewall process. No firewall changes are performed by this binary. Static allowlist changes and certificate replacement require restart in this implementation. A compromised enrolled endpoint requires revocation in both the application and relay allowlist; restart to evict existing relay sessions. Application Ticket checks remain independent of relay admission.

## Enable on the paired Linux agents

```bash
./target/release/roxifile-mesh-agent serve \
  --config ./roxifile-agent.json \
  --root 11=/path/to/authorized/root \
  --listen 0.0.0.0:41820 \
  --enable-quic \
  --quic-relay-url https://relay.example.test:8443/ \
  --quic-qad-port 7842
```

Use the actual shared root ID/path on each device. If a private CA issues the relay certificate, add `--quic-relay-ca /path/to/relay-ca.pem` to trust that CA bundle only. Certificate verification is never disabled. For restricted networks add `--quic-relay-only` to disable direct Iroh UDP; omit QAD for relay-only testing. This does not disable the existing separate legacy LAN TCP receiver. The source and destination must configure the same trusted relay origin for fallback. Relay URLs returned by the control plane do not expand the local trust configuration.

Successful transfers report observed direct/relay QUIC TX byte counters in CLI output. Transfer mode remains `iroh_p2p`; a relay is a path within that same authenticated connection, not a new unscoped transfer ticket.

## Qualification

Use the local QA commands in TESTING.md. These launch only disposable loopback agents, a local relay and fixture certificates. For actual WAN deployment, qualify two distinct networks with direct and forced relay-only transfers, authenticated endpoint removal, certificate renewal/restart, interrupted transfer recovery, bounded concurrent traffic, and observed data path/latency. Do not claim production readiness before these gates. No default external relay or automatic public service deployment is included.

## Linux root enrollment and durable recovery

On the first launch of the updated agent, ensure each configured root is the intended mounted storage. The agent creates a private `agent-config.root-ID-*.pin` sidecar next to the configuration, scoped to the paired server/device/root ID. Do not copy it between devices, delete it automatically, or re-enroll merely because a disk is temporarily missing. If the device/inode or configured/canonical path differs, the root remains unavailable, including across restart. Reconnect the original root. A deliberate storage replacement should be enrolled as a new root ID after validating grants and outstanding transfers. Linux device/inode identity is not a stable volume UUID across all mount/reboot scenarios.

Scoped QUIC v2 retries the same active transfer ticket, resuming only from a fsynced digest-verified checkpoint. The destination keeps private reserved `.roxifile-transfer-*` directories next to transfer targets; these are not user data directories. After publication only receipt metadata remains. The janitor visits a bounded number of entries per poll, only on the enrolled Linux root, and removes known, unlocked expired journals after a 24-hour grace period; verified journals without a server acknowledgement are retained. It never removes the published file. Malformed, unknown, symlinked and incomplete initialization records are left for operator review. Do not manually edit journals or remove active locks. Physical remount, mount-swap race hardening across the full data path, storage quotas, cleanup after ambiguous orphan initialization, and Android SAF publication remain separate release gates.

## Transfer pacing and capacity

For scoped Linux QUIC, append `--mesh-rate-mib 8 --mesh-min-free-mib 64` to the agent's serve command (these are the defaults). The rate limits application file payload independently in each direction; zero disables pacing. The destination checks the actual filesystem containing the staging file and preserves the configured reserve where possible. These are local protections, not an account quota or reservation across competing processes. One outbound attempt and one scoped incoming connection run per agent. Active jobs refresh authorization during transfers; terminal cancellation/expiry is enforced in PostgreSQL and observed cooperatively by the agents. Already published content is never deleted by cancellation. QUIC v3 uses a rolling 30-minute lease for active source tickets, renewed within the final five minutes while the destination is recently online and root grants/availability hold. Absolute lifetime is 24 hours from creation; no expired/cancelled ticket is revived. Journal expiry is mutable, identity/digest/path are not. Source SHA-256 preparation precedes QUIC connection establishment, and resumed-prefix verification has a bounded 15-minute initial frame wait with authorization checks.

Before publishing, the destination requests the authenticated PostgreSQL publication fence. Cancellation before the fence wins; cancellation after the fence returns 409. Only the destination may initially confirm the durably published file; matching completion replays are idempotent. Publication authorization is not proof of actual publication. If the lease expires after authorization but before durable confirmation, the server records an ambiguous outcome for reconciliation and never deletes the user file. Physical power loss, sustained multi-hour transfers and expiry/revocation reconciliation remain release gates.

**Coordinated upgrade (protocol v3, admission and QoS):** drain active scoped transfers and stop all participating old Linux QUIC agents before changing the control plane; do not assume a disconnected peer’s previously armed snapshot is immediately revoked. Apply `2026_12_11_000001`–`2026_12_11_000008` in order, deploy the matching control-plane build, upgrade every participating Linux agent to protocol v3 with process-session and bandwidth-lease support, then restart the agents and verify fresh heartbeats before enabling a positive fleet budget. New QUIC tickets require explicit protocol capability 3; old ALPN v2 peers cannot negotiate v3. When fleet mode is enabled, agents without a current session-scoped grant fail closed. Keep fleet mode off until the rollout and fresh-grant checks are complete. LAN and Android transport semantics are unchanged; Android QUIC remains unsupported.

## Central admission and capacity reservations

The scoped Linux QUIC source reports its actual file size before starting. The control plane serializes admission in a short PostgreSQL transaction using a transaction-scoped advisory lock. Default limits are 16 global reservations, four per account, one outgoing and one incoming per registered device, and one per unordered device pair. These constants are not yet operator configurable. Unadmitted destination tickets are withheld; source attempts receive 429 for concurrency or 409 for missing/stale/insufficient capacity and stay queued. Retrying an admitted ticket does not reserve a second slot.

A fresh destination heartbeat (within 120 seconds) must include valid total/free capacity and pinned Linux root identity. The logical volume key is registered destination device ID plus st_dev; fresh samples from alias roots use the conservative minimum. Full declared bytes plus a 64 MiB floor are budgeted against free space; active staged bytes can therefore be counted twice, deliberately conservative. Local scoped writes reject a different filesystem device and retain actual file descriptor free-space checks. Failed/cancelled reservations count against concurrency during a 90-second drain; terminal bytes count until a fresh capacity report newer than the drain. Root deletion is rejected while a related reservation remains active or unreconciled. The drain is a safety margin, not proof that all remote writes stopped. Offline/corrupt states can need operator reconciliation. Different registered device IDs and cross-host NAS aliases are not automatically recognized as one physical volume; no physical allocation, kernel quota or cross-provider bandwidth guarantee. Deploy the new migration and updated agents together after draining old tickets.

### Independent publication receipts

The destination may acknowledge an existing publication through the authenticated receipt endpoint after the transfer ticket expires. The server requires the original publication fence, destination identity, root reservation, fingerprint, size and digest; this operation never creates a new ticket. The Linux maintenance scanner validates the original visible inode and content, then persists receipt.ack only after server acknowledgement. An unresolved fenced reservation remains held even after the normal drain window. If the file or mount is missing/changed or the destination credential is revoked, retain evidence for operator review. No automatic override is provided. Large-file scan cost and multi-host qualification remain open.

## Scoped LAN (Linux receiver)

The Linux Agent advertises LAN protocol capability 1, independently of Iroh. The control plane pins `lan_scoped` at transfer creation. New LAN transfers to Linux require the upgraded capability; existing unscoped Linux tickets are no longer returned. Scoped destination tickets are withheld until exact-size admission and capacity/root reservation succeed. Both endpoints retain the existing TCP framing and encrypted ticket-HMAC handshake. The LAN source device ID in the journal is a control-plane label, not a separately authenticated network identity. Receiver checks exact ticket/root/path/size, source SHA-256, fresh grant snapshots, capacity, durable prefix checkpoints and atomic no-replace publication; the server grants the publication fence before final link and accepts an independent destination receipt after retirement. The updated Android staged-file ABI validates its pending job and successful source admission before sending. LAN and QUIC transport modes cannot be changed after creation.

Linux scoped LAN has fixed local 8 MiB/s receive pacing and 64 MiB free-space floor; global/account/device/peer admission and central capacity policy apply. New scoped LAN work is paused when fleet budgeting is enabled, since its payload lane does not have distributed bandwidth leases yet. Admin admission counts include scoped LAN and QUIC; throughput telemetry remains QUIC-only. Legacy non-Linux receive paths remain outside full security parity and fleet budgeting. Do not equate ticket possession with QUIC endpoint identity or independent remote filesystem attestation.

For rollout, drain legacy sessions and stop old agents before migrating. Apply the previous eight Mesh migrations plus `2026_12_12_000001_add_mesh_lan_scope`, then deploy updated server and Linux/Android agents. An old Linux receiver without capability 1 cannot accept new jobs; a previously delivered legacy ticket cannot be instantly invalidated on a disconnected old receiver. The new migration has not been applied to local development `roxi_storage` in this task. Physical Android, WAN/multi-host, complete fd-relative transfer path, independent LAN identity/transcript binding and non-Linux durable receiver remain release gates.

### Authenticated LAN v2 (2026-12-13)

Linux now advertises capability 2 and a persistent Ed25519 key (owner-only PKCS#8 sidecar, no silent replacement). The authenticated heartbeat proves the device-ID/key binding by signature. PostgreSQL pins the first registered key and records both endpoint keys on each v2 transfer; admission, pending tickets, renewal and publication require those same keys and capability 2. First enrollment trusts the authenticated control plane; it is not external device attestation. Loss of the key requires re-enrollment, not automatic rotation. A capability withdrawal pauses scoped work and never changes the pins. Both endpoints must use the upgraded client. Android now enrolls its source identity in app-private noBackupFilesDir and uses the versioned native bridge for pinned TLS sends; inbound scoped Android publication is not implemented. TLS 1.3 mutual raw public keys protect the entire inner transfer negotiation, including its scope and existing X25519/AEAD framing. The Linux v2 listener never accepts plaintext v1 framing. Fresh scoped tickets still govern publication and recovery. No fallback to v1 for a pinned scoped transfer. Old unpinned v1 clients and legacy non-Linux paths retain their separately documented limitations.

Drain old transfers and stop agents before applying the identity migration and deploying matching versions; previous unpinned scoped tickets are not converted automatically. Use an authenticated HTTPS control plane for production; fixture HTTP is only local loopback. Independent audit, key rotation/re-enrollment UX, Android v2 runtime, non-Linux inbound, complete fd-relative I/O and fleet pacing parity remain open.

### Secure control plane and identity lifecycle (2026-12-13)

The native Control Plane client now accepts only HTTPS origins with normal WebPKI verification; HTTP is restricted to literal loopback fixture/development origins. Userinfo, path prefixes, query strings, fragments and redirects are refused. All Mesh API routes and web credential-issuance routes require framework-verified HTTPS outside local/testing. Set ROXIFILE_TRUSTED_PROXY_IPS to the exact IP addresses of trusted TLS-terminating reverse proxies (comma-separated, no wildcard/network ranges). Restrict the backend listener to those proxies and overwrite incoming forwarded headers at the proxy; this is not a substitute for edge TLS/firewall configuration. Production reverse-proxy and TLS acceptance remains to be performed.

Linux and Android v2 use a fresh random process-session credential, sent as a sensitive header over the control plane. The heartbeat signs the device ID, credential SHA-256 and recent timestamp with its pinned Ed25519 key. PostgreSQL serializes session claims, permits only one distinct live session per enrollment, and holds it for 120 seconds from the last successful authenticated request. Signed claims require clock agreement within 60 seconds. A new process waits for expiry after an ungraceful exit; the same process may reclaim after idle Doze. Legacy unpinned agents remain separately supported; previously pinned production devices must upgrade, and once session protection is enabled it cannot be withdrawn. This prevents competing distinct process sessions, not impersonation after theft of the entire active session secret and token or hardware cloning/attestation. Android's identity bootstrap exposes only the device ID; normal manifest and transfer access require the current session.

Token rotation retains the pinned public key and root grants, clears the live session and revokes outstanding tickets and signaling. Re-enrollment is deliberate replacement: retire the old device and issue a new single-use pairing code after password confirmation, with a new device ID/key and no inherited shared-root grants. Revocation is immediate at the control plane; disconnected peers cannot be recalled instantly. Fenced publications remain unresolved, preserving their reservation and receipt evidence. Audit records omit bearer/session/pairing secrets. No automatic key replacement or silent identity downgrade. The additional session migration must be applied with matching server/agent versions after draining active transfers. The live development database has not been migrated in this task.
