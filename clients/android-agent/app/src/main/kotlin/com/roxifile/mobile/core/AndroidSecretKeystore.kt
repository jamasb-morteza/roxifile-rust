package com.roxifile.mobile.core

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.io.File
import java.security.KeyStore
import java.security.MessageDigest
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Hardware-backed Android Keystore wrapper sealing per-drive credentials into `noBackupFilesDir`.
 * Raw secrets are never written to SQLite, SharedPreferences, or logs.
 */
class AndroidSecretKeystore(context: Context) {
    private val dir = File(context.noBackupFilesDir, "roxifile-sealed-secrets").apply { mkdirs() }

    fun saveSecret(alias: String, secretBytes: ByteArray) {
        requireValidAlias(alias)
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, getOrCreateMasterKey())
        cipher.updateAAD(aadBytes(alias))
        val iv = cipher.iv
        val ciphertext = cipher.doFinal(secretBytes)

        val dest = fileFor(alias)
        val tmp = File(dir, ".tmp-${System.nanoTime()}.bin")
        try {
            tmp.outputStream().use { out ->
                out.write(iv.size)
                out.write(iv)
                out.write(ciphertext)
                out.flush()
            }
            if (!tmp.renameTo(dest)) {
                tmp.copyTo(dest, overwrite = true)
                tmp.delete()
            }
        } catch (err: Exception) {
            tmp.delete()
            throw err
        } finally {
            ciphertext.fill(0)
        }
    }

    fun loadSecret(alias: String): ByteArray? {
        requireValidAlias(alias)
        val file = fileFor(alias)
        if (!file.isFile) return null
        val bytes = file.readBytes()
        if (bytes.size < 2) return null
        val ivLen = bytes[0].toInt() and 0xFF
        if (bytes.size <= 1 + ivLen) return null
        val iv = bytes.copyOfRange(1, 1 + ivLen)
        val ciphertext = bytes.copyOfRange(1 + ivLen, bytes.size)
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.DECRYPT_MODE, getOrCreateMasterKey(), GCMParameterSpec(TAG_BITS, iv))
        cipher.updateAAD(aadBytes(alias))
        return cipher.doFinal(ciphertext)
    }

    fun hasSecret(alias: String): Boolean {
        if (!isValidAlias(alias)) return false
        return fileFor(alias).isFile
    }

    fun deleteSecret(alias: String): Boolean {
        if (!isValidAlias(alias)) return false
        val file = fileFor(alias)
        return if (file.exists()) file.delete() else false
    }

    private fun getOrCreateMasterKey(): SecretKey {
        val ks = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }
        val existing = ks.getKey(MASTER_KEY_ALIAS, null) as? SecretKey
        if (existing != null) return existing
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, ANDROID_KEYSTORE)
        generator.init(
            KeyGenParameterSpec.Builder(
                MASTER_KEY_ALIAS,
                KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
            )
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .setRandomizedEncryptionRequired(true)
                .build(),
        )
        return generator.generateKey()
    }

    private fun fileFor(alias: String): File {
        val digest = MessageDigest.getInstance("SHA-256").digest(alias.toByteArray(Charsets.UTF_8))
        val hex = digest.joinToString("") { "%02x".format(it) }
        return File(dir, "$hex.bin")
    }

    private fun aadBytes(alias: String): ByteArray =
        "roxifile:android-keystore-seal:1:$alias".toByteArray(Charsets.UTF_8)

    companion object {
        private const val ANDROID_KEYSTORE = "AndroidKeyStore"
        private const val MASTER_KEY_ALIAS = "roxifile_mobile_master_seal_v1"
        private const val TRANSFORMATION = "AES/GCM/NoPadding"
        private const val TAG_BITS = 128
        private val ALIAS_REGEX = Regex("^[A-Za-z0-9._:-]{1,128}$")

        fun isValidAlias(alias: String): Boolean = ALIAS_REGEX.matches(alias)

        fun requireValidAlias(alias: String) {
            require(isValidAlias(alias)) {
                "Invalid keystore alias: allowed [A-Za-z0-9._:-], length 1..=128"
            }
        }
    }
}
