package com.pdm.android

import android.app.Application
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.pdm.android.bridge.RustBridge
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.security.MessageDigest
import java.util.UUID

sealed class ProbeUi {
    object Idle : ProbeUi()
    object Loading : ProbeUi()
    data class Success(val url: String, val probe: RustBridge.Probe) : ProbeUi()
    data class Failure(val message: String) : ProbeUi()
}

/**
 * Owns the download list state. The list starts empty — every row comes
 * from a real user action — and engine-backed downloads are polled from
 * the shared Rust engine once a second.
 */
class PdmViewModel(application: Application) : AndroidViewModel(application) {

    val bridge = RustBridge()

    private val _items = MutableStateFlow<List<DownloadItem>>(emptyList())
    val items: StateFlow<List<DownloadItem>> = _items

    private val _selectedId = MutableStateFlow("")
    val selectedId: StateFlow<String> = _selectedId

    private val _themeMode = MutableStateFlow(ThemeMode.Dark)
    val themeMode: StateFlow<ThemeMode> = _themeMode

    private val _engineVersion = MutableStateFlow<String?>(null)
    val engineVersion: StateFlow<String?> = _engineVersion

    private val _probeState = MutableStateFlow<ProbeUi>(ProbeUi.Idle)
    val probeState: StateFlow<ProbeUi> = _probeState

    private val _messages = MutableSharedFlow<String>(extraBufferCapacity = 16)
    val messages: SharedFlow<String> = _messages.asSharedFlow()

    init {
        viewModelScope.launch {
            val info = withContext(Dispatchers.IO) { bridge.info() }
            info.onSuccess { _engineVersion.value = "v${it.version}" }
        }
        viewModelScope.launch {
            while (true) {
                delay(1100)
                pollReal()
            }
        }
    }

    fun toast(message: String) {
        viewModelScope.launch { _messages.emit(message) }
    }

    fun setThemeMode(mode: ThemeMode) {
        _themeMode.value = mode
    }

    fun select(id: String) {
        _selectedId.value = id
    }

    fun selected(): DownloadItem? =
        _items.value.find { it.id == _selectedId.value } ?: _items.value.firstOrNull()

    /** Default destination folder (app-specific storage; SAF picker is a later milestone). */
    fun defaultDestDir(): File {
        val base = getApplication<Application>().getExternalFilesDir(null)
            ?: getApplication<Application>().filesDir
        return File(base, "Download/PDM").apply { mkdirs() }
    }

    fun folderPath(): String = defaultDestDir().absolutePath

    // ------------------------------------------------------------ actions

    fun retry(item: DownloadItem) {
        if (item.pendingStart) {
            startPending(item)
            return
        }
        // Engine-backed rows: the engine refuses to silently overwrite the
        // partial file, and persisted resume arrives with the
        // service/storage milestone. Never fake a restart here.
        toast("Resume needs persisted segment state — next milestone")
    }

    fun pauseOrResume(item: DownloadItem) {
        when (item.status) {
            DlStatus.Downloading -> pause(item)
            DlStatus.Paused, DlStatus.Queued, DlStatus.Failed -> resume(item)
            else -> Unit
        }
    }

    fun pause(item: DownloadItem) {
        if (item.real) {
            viewModelScope.launch {
                val result = withContext(Dispatchers.IO) { bridge.pause(item.id) }
                result.fold(
                    onSuccess = { snapshot ->
                        updateFromSnapshot(snapshot)
                        toast("Paused — resumes byte-exact")
                    },
                    onFailure = { e -> toast("Pause failed: ${e.message}") },
                )
            }
        } else {
            _items.update { list ->
                list.map {
                    if (it.id == item.id) {
                        it.copy(status = DlStatus.Paused, speedBytesPerSec = 0, activeConnections = 0)
                    } else it
                }
            }
            toast("Paused — resumes byte-exact")
        }
    }

    fun resume(item: DownloadItem) {
        if (item.pendingStart) {
            startPending(item)
            return
        }
        if (item.real) {
            toast("Resume needs persisted segment state — next milestone")
        }
    }

    fun cancel(item: DownloadItem) {
        if (item.real) {
            viewModelScope.launch {
                val result = withContext(Dispatchers.IO) { bridge.cancel(item.id) }
                result.fold(
                    onSuccess = { snapshot ->
                        updateFromSnapshot(snapshot)
                        toast("Cancelled (partial file kept for resume)")
                    },
                    onFailure = { e -> toast("Cancel failed: ${e.message}") },
                )
            }
        } else {
            _items.update { list ->
                list.map {
                    if (it.id == item.id) {
                        it.copy(
                            status = DlStatus.Canceled,
                            speedBytesPerSec = 0,
                            activeConnections = 0,
                        )
                    } else it
                }
            }
            toast("Cancelled (partial file kept for resume)")
        }
    }

    fun remove(item: DownloadItem) {
        if (item.real && item.status == DlStatus.Downloading) {
            viewModelScope.launch {
                withContext(Dispatchers.IO) { bridge.cancel(item.id) }
            }
        }
        _items.update { list -> list.filter { it.id != item.id } }
        toast("Removed ${item.name}")
    }

    fun clearHistory() {
        _items.update { list ->
            list.filter {
                it.status != DlStatus.Completed &&
                    it.status != DlStatus.Failed &&
                    it.status != DlStatus.Canceled
            }
        }
        toast("History cleared")
    }

    fun checkEngine() {
        viewModelScope.launch {
            val result = withContext(Dispatchers.IO) { bridge.info() }
            result.fold(
                onSuccess = { info ->
                    _engineVersion.value = "v${info.version}"
                    toast(
                        "Shared engine v${info.version} · " +
                            info.protocols.joinToString(", "),
                    )
                },
                onFailure = { toast("Native engine is not available in this build") },
            )
        }
    }

    // ------------------------------------------------------------ probing

    fun probe(url: String) {
        val trimmed = url.trim()
        if (trimmed.isEmpty()) {
            toast("Paste a link first")
            return
        }
        _probeState.value = ProbeUi.Loading
        viewModelScope.launch {
            val result = withContext(Dispatchers.IO) { bridge.probe(trimmed) }
            _probeState.value = result.fold(
                onSuccess = { probe -> ProbeUi.Success(trimmed, probe) },
                onFailure = { e ->
                    ProbeUi.Failure("Probe failed: ${e.message ?: "unknown error"}")
                },
            )
        }
    }

    // ------------------------------------------------------------ starting

    /**
     * Starts a real engine download (or queues it locally when
     * [startImmediately] is false). [onAdded] runs on the main dispatcher
     * after the item lands in the list.
     */
    fun addDownload(
        url: String,
        fileName: String,
        connections: Int,
        speedLimitKbps: Long,
        startImmediately: Boolean,
        onAdded: () -> Unit,
    ) {
        val name = fileName.trim().ifBlank { "download" }
        val id = UUID.randomUUID().toString()
        val destination = uniqueDestination(defaultDestDir(), name)
        val item = DownloadItem(
            id = id,
            name = destination.name,
            url = url.trim(),
            finalUrl = url.trim(),
            status = if (startImmediately) DlStatus.Downloading else DlStatus.Queued,
            progress = 0f,
            connections = connections,
            destination = destination.absolutePath,
            addedLabel = "Just now",
            pendingStart = !startImmediately,
        )
        _items.update { listOf(item) + it }
        _selectedId.value = id
        if (startImmediately) {
            startInEngine(item, connections, speedLimitKbps) { ok ->
                if (ok) onAdded()
            }
        } else {
            toast("Queued: ${item.name}")
            onAdded()
        }
    }

    private fun startPending(item: DownloadItem) {
        startInEngine(item, item.connections, 0L) { ok ->
            if (ok) toast("Downloading: ${item.name}")
        }
    }

    private fun startInEngine(
        item: DownloadItem,
        connections: Int,
        speedLimitKbps: Long,
        onDone: (Boolean) -> Unit,
    ) {
        viewModelScope.launch {
            val result = withContext(Dispatchers.IO) {
                bridge.start(
                    id = item.id,
                    url = item.url,
                    destination = item.destination,
                    connections = connections,
                    speedLimitKbps = speedLimitKbps,
                )
            }
            result.fold(
                onSuccess = { snapshot ->
                    updateFromSnapshot(snapshot)
                    toast("Downloading: ${snapshot.fileName}")
                    onDone(true)
                },
                onFailure = { e ->
                    toast("Could not start download: ${e.message ?: "engine unavailable"}")
                    onDone(false)
                },
            )
        }
    }

    private fun uniqueDestination(dir: File, fileName: String): File {
        val safe = fileName.substringAfterLast('/').ifBlank { "download" }
        var candidate = File(dir, safe)
        if (!candidate.exists()) return candidate
        val base = safe.substringBeforeLast('.', safe)
        val ext = safe.substringAfterLast('.', "")
        var n = 1
        while (true) {
            val name = if (ext.isEmpty()) "$base ($n)" else "$base ($n).$ext"
            candidate = File(dir, name)
            if (!candidate.exists()) return candidate
            n++
        }
    }

    // ------------------------------------------------------------ polling

    private suspend fun pollReal() {
        val hasReal = _items.value.any { it.real }
        if (!hasReal) return
        val result = withContext(Dispatchers.IO) { bridge.snapshots() }
        val snapshots = result.getOrNull() ?: return
        if (snapshots.isEmpty()) return
        _items.update { list ->
            list.map { item ->
                if (!item.real) {
                    item
                } else {
                    val snap = snapshots.find { it.id == item.id }
                    if (snap == null) item else itemFromSnapshot(item, snap)
                }
            }
        }
    }

    private fun updateFromSnapshot(snapshot: RustBridge.Snapshot) {
        _items.update { list ->
            list.map { item ->
                if (item.id == snapshot.id) itemFromSnapshot(item, snapshot) else item
            }
        }
    }

    private fun itemFromSnapshot(item: DownloadItem, snap: RustBridge.Snapshot): DownloadItem {
        val total = snap.totalBytes ?: item.totalBytes
        val progress = if (total > 0) {
            (snap.downloadedBytes.toFloat() / total).coerceIn(0f, 1f)
        } else {
            item.progress
        }
        return item.copy(
            name = snap.fileName.ifBlank { item.name },
            url = snap.url,
            finalUrl = snap.finalUrl,
            host = hostOf(snap.finalUrl),
            category = categoryOf(snap.fileName),
            status = statusFromBridge(snap.status),
            progress = progress,
            downloadedBytes = snap.downloadedBytes,
            totalBytes = total,
            speedBytesPerSec = snap.speedBytesPerSec,
            etaSecs = snap.etaSecs,
            connections = snap.connections.toInt(),
            activeConnections = snap.activeConnections.toInt(),
            supportsRanges = snap.supportsRanges,
            destination = snap.destination,
            error = snap.error,
            real = true,
            pendingStart = false,
        )
    }

    private fun statusFromBridge(status: String): DlStatus = when (status.lowercase()) {
        "downloading", "connecting" -> DlStatus.Downloading
        "paused" -> DlStatus.Paused
        "completed" -> DlStatus.Completed
        "failed" -> DlStatus.Failed
        "canceled", "cancelled" -> DlStatus.Canceled
        else -> DlStatus.Queued
    }

    // ------------------------------------------------------------ checksum

    fun computeSha256(item: DownloadItem, onDone: (String) -> Unit) {
        viewModelScope.launch {
            val result = withContext(Dispatchers.IO) {
                runCatching {
                    val file = File(item.destination)
                    if (!file.exists()) {
                        null
                    } else {
                        val digest = MessageDigest.getInstance("SHA-256")
                        file.inputStream().use { input ->
                            val buffer = ByteArray(1024 * 64)
                            while (true) {
                                val read = input.read(buffer)
                                if (read <= 0) break
                                digest.update(buffer, 0, read)
                            }
                        }
                        digest.digest().joinToString("") { "%02x".format(it) }
                    }
                }
            }
            onDone(result.getOrNull() ?: "Not available for this file")
        }
    }
}
