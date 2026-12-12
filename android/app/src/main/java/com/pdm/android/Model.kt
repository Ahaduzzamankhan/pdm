package com.pdm.android

import java.net.URI
import java.util.Locale

enum class DlStatus {
    Downloading,
    Paused,
    Queued,
    Completed,
    Failed,
    Canceled;

    fun label(): String = when (this) {
        Downloading -> "Downloading"
        Paused -> "Paused"
        Queued -> "Queued"
        Completed -> "Completed"
        Failed -> "Failed"
        Canceled -> "Canceled"
    }
}

/**
 * One row in the download list. Every item comes from a real user action:
 * either a download started through the Add screen (backed by the shared
 * Rust engine, [real] = true, polled from UniFFI snapshots) or a queued
 * entry the user created there that has not started yet ([pendingStart]).
 * There is no sample/demo data anywhere in the app.
 */
data class DownloadItem(
    val id: String,
    val name: String,
    val url: String,
    val finalUrl: String = url,
    val host: String = hostOf(url),
    val category: String = categoryOf(name),
    val status: DlStatus = DlStatus.Queued,
    /** 0f..1f */
    val progress: Float = 0f,
    val downloadedBytes: Long = 0,
    val totalBytes: Long = 0,
    val speedBytesPerSec: Long = 0,
    val etaSecs: Long? = null,
    val connections: Int = 32,
    val activeConnections: Int = 0,
    val supportsRanges: Boolean = true,
    val destination: String = "",
    val addedLabel: String = "",
    val error: String? = null,
    /** True once the shared Rust engine owns this download. */
    val real: Boolean = false,
    /** Queued from the Add screen but not started in the engine yet. */
    val pendingStart: Boolean = false,
) {
    val extLabel: String get() = extLabelOf(name)
    val percent: Int get() = (progress.coerceIn(0f, 1f) * 100).toInt()
}

fun extOf(name: String): String =
    name.substringAfterLast('.', "").lowercase(Locale.ROOT)

fun extLabelOf(name: String): String {
    val ext = extOf(name).uppercase(Locale.ROOT)
    return when {
        ext.isEmpty() -> "FILE"
        ext.length <= 3 -> ext
        else -> ext.take(3)
    }
}

fun categoryOf(name: String): String = when (extOf(name)) {
    "iso", "img", "dmg", "exe", "msi", "deb", "rpm", "appimage", "pkg", "apk" -> "Programs"
    "mp4", "mkv", "webm", "mov", "avi" -> "Video"
    "mp3", "flac", "wav", "ogg", "m4a" -> "Music"
    "zip", "tar", "gz", "xz", "7z", "zst", "bz2" -> "Compressed"
    "pdf", "doc", "docx", "txt", "epub" -> "Documents"
    else -> "Files"
}

fun hostOf(url: String): String = try {
    URI(url).host ?: url
} catch (e: Exception) {
    url
}

object Fmt {
    fun bytes(value: Long): String {
        if (value <= 0) return "0 B"
        val units = arrayOf("B", "KB", "MB", "GB", "TB")
        var v = value.toDouble()
        var i = 0
        while (v >= 1024.0 && i < units.size - 1) {
            v /= 1024.0
            i++
        }
        val formatted = if (i == 0 || v >= 100) {
            String.format(Locale.ROOT, "%.0f", v)
        } else {
            String.format(Locale.ROOT, "%.1f", v)
        }
        return "$formatted ${units[i]}"
    }

    fun speed(bytesPerSec: Long): String =
        if (bytesPerSec <= 0) "—" else "${bytes(bytesPerSec)}/s"

    fun eta(secs: Long?): String {
        if (secs == null || secs < 0) return ""
        val s = secs
        return when {
            s < 60 -> "${s}s left"
            s < 3600 -> "${s / 60}m ${s % 60}s left"
            else -> "${s / 3600}h ${(s % 3600) / 60}m left"
        }
    }
}
