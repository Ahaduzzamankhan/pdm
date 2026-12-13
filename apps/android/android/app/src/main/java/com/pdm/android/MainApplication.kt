package com.pdm.android

import android.app.Application
import com.facebook.react.ReactApplication
import com.facebook.react.ReactHost
import com.facebook.react.ReactNativeHost
import com.facebook.react.ReactPackage
import com.facebook.react.defaults.DefaultReactHost
import com.facebook.react.defaults.DefaultReactNativeHost
import com.facebook.soloader.SoLoader
import com.pdm.android.engine.PdmEngineHolder
import com.pdm.android.engine.PdmEnginePackage

/**
 * Process entry point. The New Architecture (Fabric/TurboModules) is off:
 * the download engine is a plain NativeModule over the shared Rust library,
 * and the legacy bridge is the smallest, most stable Android integration for
 * UniFFI callbacks.
 */
class MainApplication : Application(), ReactApplication {

    override val reactNativeHost: ReactNativeHost =
        object : DefaultReactNativeHost(this) {
            override fun getPackages(): List<ReactPackage> = listOf(PdmEnginePackage())

            override fun getJSMainModuleName(): String = "index"

            override fun getUseDeveloperSupport(): Boolean = BuildConfig.DEBUG

            override val isNewArchEnabled: Boolean = false
            override val isHermesEnabled: Boolean = true
        }

    override val reactHost: ReactHost
        get() = DefaultReactHost.getDefaultReactHost(applicationContext, reactNativeHost)

    override fun onCreate() {
        super.onCreate()
        SoLoader.init(this, false)
        // Warm the shared engine outside the UI lifecycle, so a task list
        // restored from disk is usable before React finishes mounting.
        PdmEngineHolder.attach(this)
    }
}
