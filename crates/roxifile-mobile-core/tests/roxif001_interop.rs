use std::io::{Cursor, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use roxifile_mobile_core::vault::{
    MetadataEnvelope, ProtectedMetadata, ROXIF001_CHUNK_SIZE, VaultContext, VaultEnvelope, create_recovery_kit,
    create_vault, decrypt_contents, decrypt_metadata, decrypt_stream, encrypt_contents, encrypt_metadata,
    read_recovery_kit, unlock_vault, unlock_vault_with_recovery,
};
use serde::{Deserialize, Serialize};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root")
}

fn ts_module_url() -> String {
    let path = repo_root().join("resources/js/lib/roxif001-crypto.ts");
    format!("file://{}", path.display())
}

fn run_node_json(script: &str, payload: &str) -> String {
    let mut child = Command::new("node")
        .arg("--input-type=module")
        .arg("-e")
        .arg(script)
        .env("ROXIF_MODULE", ts_module_url())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn node for ROXIF001 interop");
    child
        .stdin
        .take()
        .expect("node stdin piped")
        .write_all(payload.as_bytes())
        .expect("write interop payload to stdin");
    let output = child.wait_with_output().expect("wait for node interop");
    assert!(
        output.status.success(),
        "node interop failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("node stdout utf-8")
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TsExportBundle {
    envelope: VaultEnvelope,
    recovery_kit_json: String,
    zero_cipher_b64: String,
    big_cipher_b64: String,
    metadata_envelope: MetadataEnvelope,
    metadata_identity: String,
    expected_metadata: ProtectedMetadata,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RustExportBundle {
    context: VaultContext,
    password: String,
    envelope: VaultEnvelope,
    recovery_kit_json: String,
    zero_cipher_b64: String,
    big_cipher_b64: String,
    metadata_envelope: MetadataEnvelope,
    metadata_identity: String,
    expected_metadata: ProtectedMetadata,
    expected_big_sha256: String,
}

fn verify_scope_roundtrip(ctx: VaultContext, scope_label: &str) {
    let password = "interop-strong-vault-pass";
    let mut big_plain = vec![0u8; ROXIF001_CHUNK_SIZE + 200_000];
    for (i, b) in big_plain.iter_mut().enumerate() {
        *b = ((i * 13 + 7) & 0xff) as u8;
    }

    // 1. TypeScript -> Rust
    let ts_encrypt_script = r#"
const { readFileSync } = await import('node:fs');
const {
    createRecoveryKit,
    createVault,
    encryptContents,
    encryptMetadata,
} = await import(process.env.ROXIF_MODULE);

const req = JSON.parse(readFileSync(0, 'utf8'));
const ctx = req.context;
const created = await createVault(req.password, ctx);
const kit = await createRecoveryKit(created.envelope, req.password, ctx, false);
const zero = await encryptContents(new Uint8Array(0), created.key, ctx);
const bigPlain = new Uint8Array(Buffer.from(req.bigPlainB64, 'base64'));
const big = await encryptContents(bigPlain, created.key, ctx);
const meta = {
    name: 'interop-فایل.pdf',
    mime: 'application/pdf',
    tags: ['interop', 'فارسی'],
    description: 'TS to Rust verified payload',
};
const metaId = 'interop_ts_to_rust_1';
const metaEnv = await encryptMetadata(meta, created.key, ctx, metaId);
process.stdout.write(JSON.stringify({
    envelope: created.envelope,
    recoveryKitJson: JSON.stringify(kit),
    zeroCipherB64: Buffer.from(zero.ciphertext).toString('base64'),
    bigCipherB64: Buffer.from(big.ciphertext).toString('base64'),
    metadataEnvelope: metaEnv,
    metadataIdentity: metaId,
    expectedMetadata: meta,
}));
"#;

    let ts_req = serde_json::json!({
        "context": ctx,
        "password": password,
        "bigPlainB64": STANDARD.encode(&big_plain),
    });
    let ts_out = run_node_json(ts_encrypt_script, &ts_req.to_string());
    let ts_bundle: TsExportBundle = serde_json::from_str(&ts_out).expect("parse TS bundle");

    let key_pw = unlock_vault(&ts_bundle.envelope, password, &ctx)
        .unwrap_or_else(|e| panic!("Rust unlock TS vault ({scope_label}): {e}"));
    let kit_secret = read_recovery_kit(&ts_bundle.recovery_kit_json, &ctx).expect("Rust read TS recovery kit");
    let kit_value: serde_json::Value = serde_json::from_str(&ts_bundle.recovery_kit_json).expect("kit json");
    let kit_env: VaultEnvelope = serde_json::from_value(kit_value["envelope"].clone()).expect("kit envelope");
    let key_rec = unlock_vault_with_recovery(&kit_env, &kit_secret, &ctx).expect("Rust unlock TS recovery kit");

    let zero_cipher = STANDARD.decode(&ts_bundle.zero_cipher_b64).expect("zero b64");
    assert_eq!(
        decrypt_contents(&zero_cipher, &key_pw, &ctx).expect("Rust decrypt TS 0B"),
        Vec::<u8>::new()
    );

    let big_cipher = STANDARD.decode(&ts_bundle.big_cipher_b64).expect("big b64");
    assert_eq!(
        decrypt_contents(&big_cipher, &key_rec, &ctx).expect("Rust decrypt TS 1.2 MiB"),
        big_plain
    );
    let mut streamed_out = Vec::new();
    decrypt_stream(&mut Cursor::new(&big_cipher), &mut streamed_out, &key_pw, &ctx)
        .expect("Rust stream decrypt TS 1.2 MiB");
    assert_eq!(streamed_out, big_plain);

    let decoded_meta = decrypt_metadata(
        &ts_bundle.metadata_envelope,
        &key_pw,
        &ctx,
        &ts_bundle.metadata_identity,
    )
    .expect("Rust decrypt TS metadata");
    assert_eq!(decoded_meta, ts_bundle.expected_metadata);

    // 2. Rust -> TypeScript
    let rust_vault = create_vault(password, &ctx).expect("Rust create vault");
    let rust_kit = create_recovery_kit(&rust_vault.envelope, password, &ctx, false).expect("Rust kit");
    let rust_zero = encrypt_contents(&[], &rust_vault.key, &ctx).expect("Rust encrypt 0B");
    let rust_big = encrypt_contents(&big_plain, &rust_vault.key, &ctx).expect("Rust encrypt big");
    let rust_meta = ProtectedMetadata {
        name: "م-vault-note.txt".to_owned(),
        mime: "text/plain".to_owned(),
        tags: vec!["rust".to_owned(), "موبایل".to_owned()],
        description: "Rust to TS verified payload".to_owned(),
    };
    let rust_meta_id = "interop_rust_to_ts_1".to_owned();
    let rust_meta_env =
        encrypt_metadata(&rust_meta, &rust_vault.key, &ctx, &rust_meta_id).expect("Rust encrypt metadata");

    let rust_bundle = RustExportBundle {
        context: ctx,
        password: password.to_owned(),
        envelope: rust_vault.envelope,
        recovery_kit_json: serde_json::to_string(&rust_kit).expect("serialize rust kit"),
        zero_cipher_b64: STANDARD.encode(&rust_zero.ciphertext),
        big_cipher_b64: STANDARD.encode(&rust_big.ciphertext),
        metadata_envelope: rust_meta_env,
        metadata_identity: rust_meta_id,
        expected_metadata: rust_meta,
        expected_big_sha256: rust_big.expected_sha256,
    };

    let ts_decrypt_script = r#"
import assert from 'node:assert/strict';
const { readFileSync } = await import('node:fs');
const {
    decryptContents,
    decryptMetadata,
    readRecoveryKit,
    unlockVault,
} = await import(process.env.ROXIF_MODULE);

const b = JSON.parse(readFileSync(0, 'utf8'));
const keyPw = await unlockVault(b.envelope, b.password, b.context);
const kitSecret = readRecoveryKit(b.recoveryKitJson, b.context);
const kitObj = JSON.parse(b.recoveryKitJson);
const keyRec = await unlockVault(kitObj.envelope, kitSecret, b.context, true);

const zeroPlain = await decryptContents(new Uint8Array(Buffer.from(b.zeroCipherB64, 'base64')), keyPw, b.context);
assert.equal(zeroPlain.byteLength, 0);

const bigCipher = new Uint8Array(Buffer.from(b.bigCipherB64, 'base64'));
const digestBuf = await globalThis.crypto.subtle.digest('SHA-256', bigCipher);
const digestHex = Array.from(new Uint8Array(digestBuf), (x) => x.toString(16).padStart(2, '0')).join('');
assert.equal(digestHex, b.expectedBigSha256);

const bigPlain = await decryptContents(bigCipher, keyRec, b.context);
assert.equal(bigPlain.byteLength, 1024 * 1024 + 200_000);
for (let i = 0; i < bigPlain.byteLength; i++) {
    assert.equal(bigPlain[i], (i * 13 + 7) & 0xff);
}

const meta = await decryptMetadata(b.metadataEnvelope, keyPw, b.context, b.metadataIdentity);
assert.deepEqual(meta, b.expectedMetadata);
process.stdout.write(JSON.stringify({ ok: true }));
"#;

    let ts_verify_out = run_node_json(
        ts_decrypt_script,
        &serde_json::to_string(&rust_bundle).expect("serialize rust bundle"),
    );
    let parsed: serde_json::Value = serde_json::from_str(&ts_verify_out).expect("verify json");
    assert_eq!(parsed["ok"], serde_json::Value::Bool(true));
}

#[test]
fn bidirectional_roxif001_interop_connection_and_managed_drive() {
    verify_scope_roundtrip(VaultContext::connection(77, 13), "connection");
    verify_scope_roundtrip(VaultContext::managed_drive(77, 13), "managed_drive");
}
