package com.roxifile.mobile.gallery

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.MediaMetadataRetriever
import android.util.LruCache
import com.roxifile.mobile.core.ItemKind
import com.roxifile.mobile.core.ItemSummary
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File

/**
 * Bounded 16 MiB in-memory thumbnail cache for local standard images and videos.
 * Strictly refuses `ROXIF001` Protected items so plaintext thumbnails are never generated or cached.
 */
class LocalThumbnailLoader(
    private val resolveLocalPath: (String) -> String?,
) {
    private val cache = object : LruCache<String, Bitmap>(CACHE_BYTES) {
        override fun sizeOf(key: String, value: Bitmap): Int = value.byteCount
    }

    suspend fun loadThumbnail(item: ItemSummary, maxSizePx: Int = DEFAULT_THUMB_PX): Bitmap? {
        if (item.isProtected) return null
        if (item.kind != ItemKind.IMAGE && item.kind != ItemKind.VIDEO) return null
        val key = "${item.id}:$maxSizePx"
        cache.get(key)?.let { return it }

        return withContext(Dispatchers.IO) {
            val path = resolveLocalPath(item.id) ?: return@withContext null
            val file = File(path)
            if (!file.isFile) return@withContext null
            val bmp = runCatching {
                when (item.kind) {
                    ItemKind.IMAGE -> decodeSampledImage(file.absolutePath, maxSizePx)
                    ItemKind.VIDEO -> decodeVideoFrame(file.absolutePath, maxSizePx)
                    else -> null
                }
            }.getOrNull()
            if (bmp != null) {
                cache.put(key, bmp)
            }
            bmp
        }
    }

    suspend fun loadFullImage(item: ItemSummary, maxSizePx: Int = FULL_IMAGE_MAX_PX): Bitmap? {
        if (item.isProtected || item.kind != ItemKind.IMAGE) return null
        return withContext(Dispatchers.IO) {
            val path = resolveLocalPath(item.id) ?: return@withContext null
            runCatching { decodeSampledImage(path, maxSizePx) }.getOrNull()
        }
    }

    fun clear() {
        cache.evictAll()
    }

    private fun decodeSampledImage(path: String, maxSizePx: Int): Bitmap? {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(path, bounds)
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
        var sample = 1
        while (bounds.outWidth / sample > maxSizePx * 2 || bounds.outHeight / sample > maxSizePx * 2) {
            sample *= 2
        }
        val opts = BitmapFactory.Options().apply {
            inSampleSize = sample
            inPreferredConfig = Bitmap.Config.ARGB_8888
        }
        return BitmapFactory.decodeFile(path, opts)
    }

    private fun decodeVideoFrame(path: String, maxSizePx: Int): Bitmap? {
        val retriever = MediaMetadataRetriever()
        return try {
            retriever.setDataSource(path)
            val raw = retriever.getFrameAtTime(0L, MediaMetadataRetriever.OPTION_CLOSEST_SYNC) ?: return null
            val scale = maxSizePx.toFloat() / maxOf(raw.width, raw.height).coerceAtLeast(1)
            if (scale < 1f) {
                Bitmap.createScaledBitmap(
                    raw,
                    (raw.width * scale).toInt().coerceAtLeast(1),
                    (raw.height * scale).toInt().coerceAtLeast(1),
                    true,
                ).also { if (it !== raw) raw.recycle() }
            } else {
                raw
            }
        } finally {
            runCatching { retriever.release() }
        }
    }

    companion object {
        private const val CACHE_BYTES = 16 * 1024 * 1024
        private const val DEFAULT_THUMB_PX = 384
        private const val FULL_IMAGE_MAX_PX = 1600
    }
}
