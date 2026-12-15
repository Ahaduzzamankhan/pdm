package com.pdm.android.engine

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.content.ContextCompat
import com.facebook.react.bridge.Promise
import com.facebook.react.bridge.ReactApplicationContext
import com.facebook.react.bridge.ReactContextBaseJavaModule
import com.facebook.react.bridge.ReactMethod
import org.json.JSONArray
import org.json.JSONObject
import java.util.concurrent.Executors

/**
 * Thin React Native bridge over [PdmEngineHolder]. It moves JSON strings and
 * promises; it never downloads, probes or parses media itself.
 *
 * Events: `PDM_DOWNLOADS_CHANGED` carries the full task list as a JSON string.
 * The holder already coalesces engine events to one update per 250 ms.
 */
class PdmEngineModule(private val context: ReactApplicationContext) :
    ReactContextBaseJavaModule(context) {

    private val io = Executors.newCachedThreadPool()
    private var listening = false

    override fun getName(): String = "PdmEngine"

    init {
        PdmEngineHolder.attach(context)
    }

    private fun startListening() {
        if (listening) return
        listening = true
        PdmEngineHolder.setListener(LISTENER) { tasks ->
            // The holder posts this callback to the main thread. After the
            // activity is gone (or React Native is tearing down) emitting can
            // throw; a missing UI update must never crash the download
            // service process.
            runCatching {
                val payload = JSONArray(tasks.map { it.toJson() }).toString()
                context.emitDeviceEvent(EVENT_NAME, payload)
            }
        }
    }

    override fun invalidate() {
        listening = false
        PdmEngineHolder.clearListener(LISTENER)
        io.shutdown()
        super.invalidate()
    }

    @ReactMethod
    fun initialize(promise: Promise) {
        startListening()
        io.execute {
            val info = PdmEngineHolder.engineInfo()
            if (info == null) {
                promise.reject("engine_unavailable", "The shared Rust engine did not load")
                return@execute
            }
            // A stale .so from an older build must not run against this UI.
            if (info.apiVersion != BRIDGE_API_VERSION) {
                promise.reject(
                    "bridge_api_mismatch",
                    "Native bridge is v${info.apiVersion}, the UI needs v$BRIDGE_API_VERSION",
                )
                return@execute
            }
            val json = JSONObject().apply {
                put("version", info.version)
                put("apiVersion", info.apiVersion)
                put("protocols", JSONArray(info.protocols))
                put("defaultConnections", info.defaultConnections)
            }
            promise.resolve(json.toString())
        }
    }

    @ReactMethod
    fun getDownloads(promise: Promise) {
        startListening()
        promise.resolve(PdmEngineHolder.tasksJson())
    }

    @ReactMethod
    fun addDownload(
        url: String,
        fileName: String?,
        connections: Double,
        speedLimitKbps: Double,
        startNow: Boolean,
        promise: Promise,
    ) {
        startListening()
        val task = PdmEngineHolder.add(
            url = url,
            fileName = fileName,
            connections = connections.toInt(),
            speedLimitKbps = speedLimitKbps.toLong(),
            startNow = startNow,
        )
        if (startNow && task.isActive()) PdmDownloadService.ensure(context)
        promise.resolve(task.toJson().toString())
    }

    @ReactMethod
    fun pauseDownload(id: String, promise: Promise) {
        PdmEngineHolder.pause(id)
        promise.resolve(PdmEngineHolder.taskJson(id))
    }

    @ReactMethod
    fun resumeDownload(id: String, promise: Promise) {
        PdmEngineHolder.resume(id)
        if (PdmEngineHolder.task(id)?.isActive() == true) {
            PdmDownloadService.ensure(context)
        }
        promise.resolve(PdmEngineHolder.taskJson(id))
    }

    @ReactMethod
    fun cancelDownload(id: String, promise: Promise) {
        PdmEngineHolder.cancel(id)
        promise.resolve(PdmEngineHolder.taskJson(id))
    }

    @ReactMethod
    fun removeDownload(id: String, promise: Promise) {
        PdmEngineHolder.remove(id)
        promise.resolve(true)
    }

    @ReactMethod
    fun clearFinished(promise: Promise) {
        PdmEngineHolder.clearFinished()
        promise.resolve(true)
    }

    @ReactMethod
    fun probeUrl(url: String, promise: Promise) {
        PdmEngineHolder.probe(url) { result ->
            result.fold(
                onSuccess = { probe ->
                    val json = JSONObject().apply {
                        put("fileName", probe.fileName)
                        put("finalUrl", probe.finalUrl)
                        put("totalBytes", probe.totalBytes ?: 0L)
                        put("supportsRanges", probe.supportsRanges)
                        put("contentType", probe.contentType ?: JSONObject.NULL)
                    }
                    promise.resolve(json.toString())
                },
                onFailure = { error ->
                    promise.reject("probe_failed", error.message, error)
                },
            )
        }
    }

    @ReactMethod
    fun setSpeedLimit(kbps: Double) {
        PdmEngineHolder.setSpeedLimit(kbps.toLong())
        PdmEngineHolder.setSetting("speed_limit_kbps", kbps.toLong().toString())
    }

    @ReactMethod
    fun setWifiOnly(enabled: Boolean) {
        PdmEngineHolder.setWifiOnly(enabled)
    }

    @ReactMethod
    fun getDefaultDirectory(promise: Promise) {
        promise.resolve(PdmEngineHolder.downloadDirectory().absolutePath)
    }

    @ReactMethod
    fun getSettings(promise: Promise) {
        promise.resolve(
            JSONObject()
                .put("speedLimitKbps", PdmEngineHolder.setting("speed_limit_kbps", "0").toLong())
                .put("connections", PdmEngineHolder.setting("connections", "8").toInt())
                .toString(),
        )
    }

    @ReactMethod
    fun getSetting(key: String, fallback: String, promise: Promise) {
        promise.resolve(PdmEngineHolder.setting(key, fallback))
    }

    @ReactMethod
    fun setSetting(key: String, value: String, promise: Promise) {
        PdmEngineHolder.setSetting(key, value)
        promise.resolve(true)
    }

    @ReactMethod
    fun hasNotificationPermission(promise: Promise) {
        promise.resolve(notificationsAllowed())
    }

    @ReactMethod
    fun requestNotificationPermission() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
        if (notificationsAllowed()) return
        currentActivity?.requestPermissions(
            arrayOf(Manifest.permission.POST_NOTIFICATIONS),
            NOTIFICATION_REQUEST,
        )
    }

    private fun notificationsAllowed(): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return true
        return ContextCompat.checkSelfPermission(
            context,
            Manifest.permission.POST_NOTIFICATIONS,
        ) == PackageManager.PERMISSION_GRANTED
    }

    // Required by NativeEventEmitter on Android; no queue to add to.
    @ReactMethod
    fun addListener(eventName: String) {
        startListening()
    }

    @ReactMethod
    fun removeListeners(count: Double) = Unit

    private companion object {
        const val LISTENER = "react-native"
        const val EVENT_NAME = "PDM_DOWNLOADS_CHANGED"
        const val NOTIFICATION_REQUEST = 7101
        const val BRIDGE_API_VERSION = 2
    }
}
