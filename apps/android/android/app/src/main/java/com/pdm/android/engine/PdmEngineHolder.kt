package com.pdm.android.engine

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.Handler
import android.os.Looper
import com.pdm.android.bridge.RustBridge
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.UUID
import java.util.concurrent.Executors

/**
 * One task as the UI sees it. Every field is filled from a Rust engine
 * snapshot; nothing here computes download state on its own.
 */
data class TaskRecord(
    var id: String,
    var url: String,
    var fileName: String,
    var destination: String,
    var protocol: String,
    var status: String,
    var totalBytes: Long,
    var downloadedBytes: Long,
    var speedBytesPerSec: Long,
    var etaSecs: Long?,
    var connections: Int,
    var activeConnections: Int,
    var supportsRanges: Boolean,
    var error: String?,
    var addedAt: Long,
) {
    fun toJson(): JSONObject = JSONObject().apply {
        put("id", id)
        put("url", url)
        put("fileName", fileName)
        put("destination", destination)
        put("protocol", protocol)
        put("status", status)
        put("totalBytes", totalBytes)
        put("downloadedBytes", downloadedBytes)
        put("speedBytesPerSec", speedBytesPerSec)
        put("etaSecs", etaSecs ?: JSONObject.NULL)
        put("connections", connections)
        put("activeConnections", activeConnections)
        put("supportsRanges", supportsRanges)
        put("error", error ?: JSONObject.NULL)
        put("addedAt", addedAt)
    }

    companion object {
        fun fromJson(json: JSONObject): TaskRecord? {
            val id = json.optString("id").takeIf { it.isNotBlank() } ?: return null
            return TaskRecord(
                id = id,
                url = json.optString("url"),
                fileName = json.optString("fileName", "download"),
                destination = json.optString("destination"),
                protocol = json.optString("protocol", "http"),
                status = json.optString("status", "paused"),
                totalBytes = json.optLong("totalBytes", 0L),
                downloadedBytes = json.optLong("downloadedBytes", 0L),
                speedBytesPerSec = 0L,
                etaSecs = null,
                connections = json.optInt("connections", 8),
                activeConnections = 0,
                supportsRanges = json.optBoolean("supportsRanges", true),
                error = json.optString("error").takeIf { it.isNotBlank() && it != "null" },
                addedAt = json.optLong("addedAt", 0L),
            )
        }
    }
}

/**
 * Owns every task and the single Rust engine instance for the whole process.
 *
 * The holder lives outside the React Native lifecycle: the foreground service
 * starts it, keeps it alive while downloads run, and the UI only reads the
 * cached snapshots. Closing the app therefore does not stop a download.
 *
 * Engine events arrive on a Tokio worker thread. They are applied under a
 * lock, coalesced for 250 ms, then persisted and published once on the main
 * thread, so the UI never sees a burst of partial lists.
 */
object PdmEngineHolder {

    private const val PREFS = "pdm.android.tasks"
    private const val TASKS_KEY = "tasks"
    private const val SETTINGS = "pdm.android.settings"
    private const val FLUSH_MS = 250L

    private val bridge = RustBridge()
    private val io = Executors.newCachedThreadPool()
    private val main = Handler(Looper.getMainLooper())
    private val lock = Any()

    private var appContext: Context? = null
    private val tasks = LinkedHashMap<String, TaskRecord>()
    private val listeners = LinkedHashMap<String, (List<TaskRecord>) -> Unit>()
    private var flushScheduled = false
    private var observerInstalled = false
    private var wifiOnly = false

    /** True when the native engine loaded and answered. */
    var engineAvailable: Boolean = false
        private set

    fun attach(context: Context) {
        val firstAttach = synchronized(lock) {
            if (appContext != null) {
                false
            } else {
                appContext = context.applicationContext
                wifiOnly = settingFrom(context, "wifi_only", "0") == "1"
                load()
                true
            }
        }
        if (firstAttach) {
            // Loading the native library and starting the Rust runtime can
            // take tens of milliseconds on older phones. Never do that on the
            // application main thread during startup: an ANR or a native
            // loader failure there kills the app before the first screen.
            io.execute { installObserver() }
        }
    }

    /** New transfers wait while the device is not on an unmetered link. */
    fun setWifiOnly(enabled: Boolean) {
        wifiOnly = enabled
        setSetting("wifi_only", if (enabled) "1" else "0")
    }

    private fun isUnmetered(): Boolean {
        val context = appContext ?: return true
        val manager = context.getSystemService(ConnectivityManager::class.java) ?: return true
        val network = manager.activeNetwork ?: return false
        val capabilities = manager.getNetworkCapabilities(network) ?: return false
        return capabilities.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) ||
            capabilities.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) ||
            capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
    }

    fun setListener(key: String, listener: (List<TaskRecord>) -> Unit) {
        synchronized(lock) { listeners[key] = listener }
        listener(snapshotList())
    }

    fun clearListener(key: String) {
        synchronized(lock) { listeners.remove(key) }
    }

    // --------------------------------------------------------------- queries

    fun snapshotList(): List<TaskRecord> = synchronized(lock) { tasks.values.toList() }

    fun task(id: String): TaskRecord? = synchronized(lock) { tasks[id] }

    fun tasksJson(): String = JSONArray(snapshotList().map { it.toJson() }).toString()

    fun taskJson(id: String): String? = task(id)?.toJson()?.toString()

    fun activeCount(): Int =
        snapshotList().count { it.status == "downloading" || it.status == "connecting" }

    fun downloadDirectory(): File {
        val context = appContext ?: error("holder is not attached")
        val base = context.getExternalFilesDir(null) ?: context.filesDir
        return File(base, "Download").apply { mkdirs() }
    }

    // --------------------------------------------------------------- actions

    fun add(
        url: String,
        fileName: String?,
        connections: Int,
        speedLimitKbps: Long,
        startNow: Boolean,
    ): TaskRecord {
        val trimmed = url.trim()
        val name = sanitize(fileName?.trim().orEmpty().ifBlank { deriveName(trimmed) })
        val id = UUID.randomUUID().toString()
        val destination = uniqueDestination(downloadDirectory(), name)
        val record = TaskRecord(
            id = id,
            url = trimmed,
            fileName = destination.name,
            destination = destination.absolutePath,
            protocol = protocolOf(trimmed),
            status = if (startNow) "connecting" else "queued",
            totalBytes = 0L,
            downloadedBytes = 0L,
            speedBytesPerSec = 0L,
            etaSecs = null,
            connections = connections.coerceIn(1, 32),
            activeConnections = 0,
            supportsRanges = true,
            error = null,
            addedAt = System.currentTimeMillis(),
        )
        synchronized(lock) { tasks[id] = record }
        if (startNow) start(record, speedLimitKbps)
        publish(persist = true)
        return record
    }

    fun pause(id: String) {
        val record = task(id) ?: return
        if (record.status != "downloading" && record.status != "connecting") return
        io.execute {
            bridge.pause(id).onSuccess { apply(it, "state_changed") }
            publish(persist = true)
        }
    }

    /** Continue from the saved segment map; restart cleanly if the engine lost it. */
    fun resume(id: String) {
        val record = task(id) ?: return
        if (wifiOnly && !isUnmetered()) {
            record.status = "queued"
            record.error = "Waiting for Wi-Fi"
            publish(persist = true)
            return
        }
        record.status = "connecting"
        record.error = null
        publish(persist = true)
        io.execute {
            val resumed = bridge.resume(id)
            if (resumed.isSuccess) {
                apply(resumed.getOrThrow(), "state_changed")
            } else {
                // The process restarted, so the engine has no saved segments
                // for this id. Start the same id from zero. The engine removes
                // the stale part file when its segment table is untouched.
                val started = bridge.start(
                    id = record.id,
                    url = record.url,
                    destination = record.destination,
                    connections = record.connections,
                    speedLimitKbps = 0L,
                )
                started.fold(
                    onSuccess = { apply(it, "state_changed") },
                    onFailure = { fail(record, it.message) },
                )
            }
            publish(persist = true)
        }
    }

    fun cancel(id: String) {
        val record = task(id) ?: return
        record.status = "canceled"
        record.speedBytesPerSec = 0L
        record.activeConnections = 0
        publish(persist = true)
        io.execute {
            bridge.cancel(id).onSuccess { apply(it, "state_changed") }
            publish(persist = true)
        }
    }

    fun remove(id: String) {
        val record = task(id) ?: return
        if (record.status == "downloading" || record.status == "connecting") {
            io.execute { bridge.cancel(id); bridge.remove(id) }
        } else {
            io.execute { bridge.remove(id) }
        }
        synchronized(lock) { tasks.remove(id) }
        publish(persist = true)
    }

    fun clearFinished() {
        val finished = snapshotList().filter {
            it.status == "completed" || it.status == "failed" || it.status == "canceled"
        }
        synchronized(lock) { finished.forEach { tasks.remove(it.id) } }
        io.execute { finished.forEach { bridge.remove(it.id) } }
        publish(persist = true)
    }

    fun setSpeedLimit(kbps: Long) {
        io.execute { bridge.setSpeedLimit(kbps) }
    }

    fun probe(url: String, callback: (Result<RustBridge.Probe>) -> Unit) {
        io.execute { callback(bridge.probe(url)) }
    }

    fun engineInfo(): RustBridge.Info? =
        bridge.info().getOrNull()?.also { engineAvailable = true }

    private fun start(record: TaskRecord, speedLimitKbps: Long) {
        if (wifiOnly && !isUnmetered()) {
            synchronized(lock) {
                record.status = "queued"
                record.error = "Waiting for Wi-Fi"
            }
            publish(persist = true)
            return
        }
        io.execute {
            bridge.start(
                id = record.id,
                url = record.url,
                destination = record.destination,
                connections = record.connections,
                speedLimitKbps = speedLimitKbps,
            ).fold(
                onSuccess = { apply(it, "state_changed") },
                onFailure = { fail(record, it.message) },
            )
            publish(persist = true)
        }
    }

    private fun fail(record: TaskRecord, message: String?) {
        synchronized(lock) {
            val current = tasks[record.id] ?: return
            current.status = "failed"
            current.error = message ?: "the engine refused the download"
            current.speedBytesPerSec = 0L
            current.activeConnections = 0
        }
    }

    // --------------------------------------------------------------- events

    private fun installObserver() {
        synchronized(lock) {
            if (observerInstalled) return
            observerInstalled = true
        }
        val installed = runCatching {
            bridge.observe { snapshot, phase, _ ->
                apply(snapshot, phase)
                publish(persist = phase == "finished")
            }
        }.getOrDefault(false)
        if (installed) {
            engineAvailable = runCatching { bridge.info().isSuccess }.getOrDefault(false)
        } else {
            // A failed load is retried on the next attach instead of being
            // remembered as permanently installed.
            synchronized(lock) { observerInstalled = false }
            engineAvailable = false
        }
    }

    /** Called from any thread. Only the holder mutates task state. */
    private fun apply(snapshot: RustBridge.Snapshot, phase: String) {
        synchronized(lock) {
            val record = tasks[snapshot.id] ?: return
            record.url = snapshot.url
            record.fileName = snapshot.fileName.ifBlank { record.fileName }
            record.destination = snapshot.destination.ifBlank { record.destination }
            record.protocol = snapshot.protocol
            record.status = snapshot.status
            record.totalBytes = snapshot.totalBytes ?: record.totalBytes
            record.downloadedBytes = snapshot.downloadedBytes
            record.speedBytesPerSec = snapshot.speedBytesPerSec
            record.etaSecs = snapshot.etaSecs
            record.connections = snapshot.connections
            record.activeConnections = snapshot.activeConnections
            record.supportsRanges = snapshot.supportsRanges
            record.error = snapshot.error
            if (phase == "finished" && snapshot.status == "completed") {
                record.downloadedBytes = record.totalBytes
                record.etaSecs = null
            }
        }
    }

    /** Coalesce bursts into one main-thread publish. */
    private fun publish(persist: Boolean) {
        if (persist) save()
        synchronized(lock) {
            if (flushScheduled) return
            flushScheduled = true
        }
        main.postDelayed({
            synchronized(lock) { flushScheduled = false }
            val list = snapshotList()
            val callbacks = synchronized(lock) { listeners.values.toList() }
            callbacks.forEach { it(list) }
        }, FLUSH_MS)
    }

    // ------------------------------------------------------------- persistence

    private fun load() {
        val context = appContext ?: return
        val raw = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getString(TASKS_KEY, null) ?: return
        runCatching {
            val array = JSONArray(raw)
            for (index in 0 until array.length()) {
                val record = TaskRecord.fromJson(array.getJSONObject(index)) ?: continue
                // The process that owned these transfers is gone. Keep the
                // bytes on disk, but never claim a download is still running.
                if (record.status == "downloading" || record.status == "connecting") {
                    record.status = "paused"
                }
                tasks[record.id] = record
            }
        }
    }

    private fun save() {
        val context = appContext ?: return
        val raw = JSONArray(snapshotList().map { it.toJson() }).toString()
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit()
            .putString(TASKS_KEY, raw)
            .apply()
    }

    // ----------------------------------------------------------------- helpers

    fun setting(key: String, fallback: String): String {
        val context = appContext ?: return fallback
        return settingFrom(context, key, fallback)
    }

    private fun settingFrom(context: Context, key: String, fallback: String): String =
        context.getSharedPreferences(SETTINGS, Context.MODE_PRIVATE)
            .getString(key, fallback) ?: fallback

    fun setSetting(key: String, value: String) {
        val context = appContext ?: return
        context.getSharedPreferences(SETTINGS, Context.MODE_PRIVATE)
            .edit()
            .putString(key, value)
            .apply()
    }

    private fun uniqueDestination(dir: File, fileName: String): File {
        var candidate = File(dir, fileName)
        if (!candidate.exists() && !File("${candidate.absolutePath}.pdm-part").exists()) {
            return candidate
        }
        val stem = fileName.substringBeforeLast('.', fileName)
        val extension = fileName.substringAfterLast('.', "")
        var index = 1
        while (index < 10_000) {
            val name = if (extension.isEmpty()) "$stem ($index)" else "$stem ($index).$extension"
            candidate = File(dir, name)
            if (!candidate.exists() && !File("${candidate.absolutePath}.pdm-part").exists()) {
                return candidate
            }
            index++
        }
        return File(dir, "$stem-${System.currentTimeMillis()}")
    }

    private fun sanitize(name: String): String {
        val cleaned = name.map { character ->
            when (character) {
                '<', '>', ':', '"', '/', '\\', '|', '?', '*' -> '_'
                else -> character
            }.takeIf { it.code >= 0x20 } ?: '_'
        }.joinToString("").trim().trimEnd('.', ' ')
        return cleaned.ifBlank { "download" }.take(150)
    }

    private fun deriveName(url: String): String {
        if (url.startsWith("magnet:", ignoreCase = true)) {
            url.split('&')
                .firstOrNull { it.startsWith("dn=") }
                ?.removePrefix("dn=")
                ?.replace('+', ' ')
                ?.takeIf { it.isNotBlank() }
                ?.let { return it }
            return "torrent"
        }
        val inner = url.removePrefix("torrent:").removePrefix("TORRENT:")
        val path = inner.substringBefore('?').substringBefore('#')
        val last = path.split('/', '\\').lastOrNull { it.isNotBlank() } ?: return "download"
        return last
    }

    private fun protocolOf(url: String): String {
        val scheme = url.substringBefore(':').lowercase()
        return when (scheme) {
            "http", "https" -> "http"
            "ftp" -> "ftp"
            "ftps" -> "ftps"
            "sftp" -> "sftp"
            "magnet", "torrent", "file" -> "bittorrent"
            else -> "unknown"
        }
    }
}
