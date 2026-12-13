package com.pdm.android

import android.os.Bundle
import com.facebook.react.ReactActivity
import com.facebook.react.ReactActivityDelegate
import com.facebook.react.defaults.DefaultNewArchitectureEntryPoint.fabricEnabled
import com.facebook.react.defaults.DefaultReactActivityDelegate

/**
 * React Native host activity. It draws nothing itself: every screen is
 * TypeScript. The old Compose UI is gone.
 */
class MainActivity : ReactActivity() {

    override fun getMainComponentName(): String = "PDM"

    override fun createReactActivityDelegate(): ReactActivityDelegate =
        DefaultReactActivityDelegate(this, mainComponentName, fabricEnabled)

    // React Navigation keeps its own back stack; passing null stops Android
    // from restoring stale fragments after a process death.
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(null)
    }
}
