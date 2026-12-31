package dev.usetroupe.android.core.design

import android.content.Context
import android.provider.Settings
import android.view.accessibility.AccessibilityManager
import androidx.activity.compose.BackHandler
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.window.DialogProperties

@Composable
actual fun SystemBackHandler(enabled: Boolean, onBack: () -> Unit) = BackHandler(enabled, onBack)

@Composable
internal actual fun rememberReadsAloud(): () -> Boolean {
    val context = LocalContext.current
    return remember(context) {
        val reader = context.getSystemService(Context.ACCESSIBILITY_SERVICE) as? AccessibilityManager
        { reader?.isTouchExplorationEnabled == true }
    }
}

@Composable
internal actual fun screenWidthDp(): Int = LocalConfiguration.current.screenWidthDp

@Composable
internal actual fun systemReducesMotion(): Boolean {
    val context = LocalContext.current
    return remember(context) { Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f }
}

actual val SheetWindow: DialogProperties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)
