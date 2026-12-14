package com.roxifile.mesh

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import org.json.JSONObject
import java.io.File
import java.security.MessageDigest

/**
 * Confines Android Storage Access Framework (SAF) file access strictly inside the user-selected
 * directory tree using native `DocumentsContract` APIs and streams source files in 64 KiB chunks
 * into a private temporary file for Rust `ConfinedRoot` transmission.
 */
object SafStorageBridge {
    private const val BUFFER_BYTES = 64 * 1024

    fun validateRelativePath(raw: String): List<String>? {
        val trimmed = raw.trim()
        if (trimmed.isEmpty() || trimmed.startsWith('/') || trimmed.contains('\\')) {
            return null
        }
        val segments = trimmed.split('/')
        if (segments.any { it.isEmpty() || it == "." || it == ".." }) {
            return null
        }
        return segments
    }

    fun stageSourceFile(
        context: Context,
        treeUriString: String,
        relPath: String,
        transferId: Long,
    ): File? {
        val segments = validateRelativePath(relPath) ?: return null
        val treeUri = runCatching { Uri.parse(treeUriString) }.getOrNull() ?: return null
        var currentDocId = runCatching { DocumentsContract.getTreeDocumentId(treeUri) }.getOrNull() ?: return null
        var currentMime = DocumentsContract.Document.MIME_TYPE_DIR
        val resolver = context.contentResolver
        val projection = arrayOf(
            DocumentsContract.Document.COLUMN_DOCUMENT_ID,
            DocumentsContract.Document.COLUMN_DISPLAY_NAME,
            DocumentsContract.Document.COLUMN_MIME_TYPE,
        )

        for (segment in segments) {
            val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, currentDocId)
            var matchedId: String? = null
            var matchedMime: String? = null
            resolver.query(childrenUri, projection, null, null, null)?.use { cursor ->
                val idCol = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_DOCUMENT_ID)
                val nameCol = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_DISPLAY_NAME)
                val mimeCol = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_MIME_TYPE)
                while (cursor.moveToNext()) {
                    if (cursor.getString(nameCol) == segment) {
                        matchedId = cursor.getString(idCol)
                        matchedMime = cursor.getString(mimeCol)
                        break
                    }
                }
            }
            currentDocId = matchedId ?: return null
            currentMime = matchedMime ?: "application/octet-stream"
        }

        if (currentMime == DocumentsContract.Document.MIME_TYPE_DIR) {
            return null
        }

        val stageDir = File(context.cacheDir, "mesh-stage")
        if (!stageDir.exists()) {
            stageDir.mkdirs()
        }
        val stagedFile = File(stageDir, "tx-$transferId.bin")
        val fileUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, currentDocId)
        resolver.openInputStream(fileUri)?.use { input ->
            stagedFile.outputStream().use { output ->
                val buf = ByteArray(BUFFER_BYTES)
                while (true) {
                    val read = input.read(buf)
                    if (read <= 0) break
                    output.write(buf, 0, read)
                }
            }
        } ?: return null
        return stagedFile
    }

    data class SafIndexedEntry(
        val relativePath: String,
        val mimeType: String?,
        val sizeBytes: Long,
        val sha256Hex: String?,
        val modifiedAtUnix: Long,
        val isDirectory: Boolean,
    ) {
        fun toJson(): JSONObject = JSONObject().apply {
            put("relative_path", relativePath)
            put("mime_type", mimeType)
            put("size_bytes", sizeBytes)
            put("sha256_hex", sha256Hex)
            put("modified_at_unix", modifiedAtUnix)
            put("is_directory", isDirectory)
        }
    }

    /**
     * Walks files inside the SAF tree URI without escaping the user-selected root.
     * Hashes files streaming in 64 KiB chunks up to [maxHashBytes] to avoid unbounded RAM/battery use.
     */
    fun walkIndexedEntries(
        context: Context,
        treeUriString: String,
        maxEntries: Int = 200,
        maxHashBytes: Long = 32L * 1024L * 1024L,
    ): List<SafIndexedEntry> {
        val treeUri = runCatching { Uri.parse(treeUriString) }.getOrNull() ?: return emptyList()
        val rootDocId = runCatching { DocumentsContract.getTreeDocumentId(treeUri) }.getOrNull() ?: return emptyList()
        val resolver = context.contentResolver
        val projection = arrayOf(
            DocumentsContract.Document.COLUMN_DOCUMENT_ID,
            DocumentsContract.Document.COLUMN_DISPLAY_NAME,
            DocumentsContract.Document.COLUMN_MIME_TYPE,
            DocumentsContract.Document.COLUMN_SIZE,
            DocumentsContract.Document.COLUMN_LAST_MODIFIED,
        )

        val out = ArrayList<SafIndexedEntry>()
        val queue = ArrayDeque<Triple<String, String, Int>>()
        queue.add(Triple(rootDocId, "", 0))

        while (queue.isNotEmpty() && out.size < maxEntries) {
            val (docId, prefix, depth) = queue.removeFirst()
            if (depth > 6) continue

            val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, docId)
            resolver.query(childrenUri, projection, null, null, null)?.use { cursor ->
                val idCol = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_DOCUMENT_ID)
                val nameCol = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_DISPLAY_NAME)
                val mimeCol = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_MIME_TYPE)
                val sizeCol = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_SIZE)
                val modCol = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_LAST_MODIFIED)

                while (cursor.moveToNext() && out.size < maxEntries) {
                    if (idCol < 0 || nameCol < 0) continue
                    val childId = cursor.getString(idCol) ?: continue
                    val displayName = cursor.getString(nameCol)?.trim() ?: continue
                    if (displayName.isEmpty() || displayName == "." || displayName == ".." || displayName.contains('/')) {
                        continue
                    }

                    val relPath = if (prefix.isEmpty()) displayName else "$prefix/$displayName"
                    val mime = if (mimeCol >= 0) cursor.getString(mimeCol) else null
                    val isDir = mime == DocumentsContract.Document.MIME_TYPE_DIR
                    val size = if (!isDir && sizeCol >= 0) cursor.getLong(sizeCol).coerceAtLeast(0L) else 0L
                    val modMs = if (modCol >= 0) cursor.getLong(modCol).coerceAtLeast(0L) else 0L
                    val sha = if (!isDir && size <= maxHashBytes) {
                        streamSha256(resolver, DocumentsContract.buildDocumentUriUsingTree(treeUri, childId))
                    } else {
                        null
                    }

                    out.add(
                        SafIndexedEntry(
                            relativePath = relPath,
                            mimeType = if (isDir) null else mime,
                            sizeBytes = size,
                            sha256Hex = sha,
                            modifiedAtUnix = modMs / 1000L,
                            isDirectory = isDir,
                        ),
                    )
                    if (isDir) {
                        queue.addLast(Triple(childId, relPath, depth + 1))
                    }
                }
            }
        }
        return out
    }

    private fun streamSha256(resolver: android.content.ContentResolver, fileUri: Uri): String? {
        return runCatching {
            val digest = MessageDigest.getInstance("SHA-256")
            resolver.openInputStream(fileUri)?.use { input ->
                val buf = ByteArray(BUFFER_BYTES)
                while (true) {
                    val read = input.read(buf)
                    if (read <= 0) break
                    digest.update(buf, 0, read)
                }
            } ?: return null
            digest.digest().joinToString("") { b -> "%02x".format(b) }
        }.getOrNull()
    }

    fun friendlyTreeLabel(treeUriString: String): String {
        val uri = runCatching { Uri.parse(treeUriString) }.getOrNull() ?: return treeUriString
        val docId = runCatching { DocumentsContract.getTreeDocumentId(uri) }.getOrNull() ?: return treeUriString
        val parts = docId.split(':', limit = 2)
        val volume = parts.firstOrNull().orEmpty()
        val storageLabel = if (volume.equals("primary", ignoreCase = true) || volume.isEmpty()) {
            "Internal Storage"
        } else {
            volume
        }
        val pathPart = parts.getOrNull(1).orEmpty().trim('/')
        val segs = pathPart.split('/').filter { it.isNotBlank() }
        return if (segs.isEmpty()) storageLabel else "$storageLabel / ${segs.joinToString(" / ")}"
    }
}
