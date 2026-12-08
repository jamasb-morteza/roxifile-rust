package com.roxifile.mesh

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import java.io.File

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
}
