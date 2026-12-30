package com.roxifile.mobile.vault

import android.content.Context
import com.roxifile.mobile.core.KeyWrapSummary
import com.roxifile.mobile.core.VaultContextSummary
import com.roxifile.mobile.core.VaultEnvelopeSummary
import com.roxifile.mobile.core.VaultScopeKind
import org.json.JSONObject
import java.io.File
import java.security.MessageDigest

/**
 * In-memory unlocked Vault credential scoped strictly to one drive.
 * Never persisted to disk; explicitly zeroized on [lock] or ViewModel teardown.
 */
class VaultUnlockedSession(
    val driveId: String,
    val context: VaultContextSummary,
    private val credentialChars: CharArray,
    val isRecovery: Boolean,
) {
    fun credentialString(): String = String(credentialChars)

    fun zeroize() {
        credentialChars.fill('\u0000')
    }
}

/**
 * Stores ONLY public `ROXIF001` Vault envelopes (salt, iterations, wrapped keys) inside
 * `noBackupFilesDir/roxifile-vaults/`. Never persists vault passwords or recovery secrets.
 */
class LocalVaultStore(private val dir: File) {
    init {
        dir.mkdirs()
    }

    fun hasEnvelope(driveId: String): Boolean = envelopeFile(driveId).isFile

    fun loadEnvelope(driveId: String): VaultEnvelopeSummary? {
        val file = envelopeFile(driveId)
        if (!file.isFile) return null
        return runCatching { decodeEnvelopeJson(file.readText(Charsets.UTF_8)) }.getOrNull()
    }

    fun saveEnvelope(driveId: String, envelope: VaultEnvelopeSummary) {
        val dest = envelopeFile(driveId)
        val tmp = File(dir, ".tmp-${System.nanoTime()}.envelope.json")
        try {
            tmp.writeText(encodeEnvelopeJson(envelope), Charsets.UTF_8)
            if (!tmp.renameTo(dest)) {
                tmp.copyTo(dest, overwrite = true)
                tmp.delete()
            }
        } catch (err: Exception) {
            tmp.delete()
            throw err
        }
    }

    fun deleteEnvelope(driveId: String): Boolean {
        val file = envelopeFile(driveId)
        return if (file.exists()) file.delete() else false
    }

    private fun envelopeFile(driveId: String): File {
        val safe = driveId.replace(Regex("[^A-Za-z0-9._-]"), "_")
        return File(dir, "$safe.envelope.json")
    }

    companion object {
        const val RECOVERY_KIT_FORMAT = "roxifile-recovery-v1"

        fun forApp(context: Context): LocalVaultStore =
            LocalVaultStore(File(context.noBackupFilesDir, "roxifile-vaults"))

        /** Deterministic positive JS-safe connection ID derived from a local drive ID. */
        fun localVaultContextForDrive(driveId: String): VaultContextSummary {
            val digest = MessageDigest.getInstance("SHA-256").digest(driveId.toByteArray(Charsets.UTF_8))
            var acc = 0L
            for (i in 0 until 6) {
                acc = (acc shl 8) or (digest[i].toLong() and 0xFFL)
            }
            val connectionId = (acc and 0x1FFFFFFFFFFFL).coerceAtLeast(1L)
            return VaultContextSummary(
                userId = 1L,
                connectionId = connectionId,
                scope = VaultScopeKind.CONNECTION,
            )
        }

        fun encodeEnvelopeJson(envelope: VaultEnvelopeSummary): String =
            envelopeToJson(envelope).toString(2)

        fun decodeEnvelopeJson(raw: String): VaultEnvelopeSummary =
            jsonToEnvelope(JSONObject(raw))

        /**
         * Canonical `roxifile-recovery-v1` JSON wire-compatible with `docs/ENCRYPTION.md`,
         * `roxif001-crypto.ts`, and Rust `vault_read_recovery_kit`.
         */
        fun encodeRecoveryKitJson(
            context: VaultContextSummary,
            recoverySecret: String,
            envelope: VaultEnvelopeSummary,
        ): String {
            val obj = JSONObject().apply {
                put("format", RECOVERY_KIT_FORMAT)
                put("userId", context.userId)
                put("connectionId", context.connectionId)
                put(
                    "scope",
                    if (context.scope == VaultScopeKind.MANAGED_DRIVE) "managed_drive" else "connection",
                )
                put("recoverySecret", recoverySecret)
                put("envelope", envelopeToJson(envelope))
            }
            return obj.toString(2)
        }

        fun decodeRecoveryKitEnvelope(raw: String): VaultEnvelopeSummary {
            val obj = JSONObject(raw)
            return jsonToEnvelope(obj.getJSONObject("envelope"))
        }

        private fun envelopeToJson(envelope: VaultEnvelopeSummary): JSONObject =
            JSONObject().apply {
                put("version", envelope.version)
                put("salt", envelope.salt)
                put("iterations", envelope.iterations)
                put(
                    "password",
                    JSONObject().apply {
                        put("iv", envelope.password.iv)
                        put("ciphertext", envelope.password.ciphertext)
                    },
                )
                put(
                    "recovery",
                    JSONObject().apply {
                        put("iv", envelope.recovery.iv)
                        put("ciphertext", envelope.recovery.ciphertext)
                    },
                )
            }

        private fun jsonToEnvelope(obj: JSONObject): VaultEnvelopeSummary {
            val pw = obj.getJSONObject("password")
            val rec = obj.getJSONObject("recovery")
            return VaultEnvelopeSummary(
                version = obj.getInt("version"),
                salt = obj.getString("salt"),
                iterations = obj.getInt("iterations"),
                password = KeyWrapSummary(
                    iv = pw.getString("iv"),
                    ciphertext = pw.getString("ciphertext"),
                ),
                recovery = KeyWrapSummary(
                    iv = rec.getString("iv"),
                    ciphertext = rec.getString("ciphertext"),
                ),
            )
        }
    }
}
