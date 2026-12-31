package dev.usetroupe.android.core.design

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.window.DialogProperties
import androidx.navigationevent.NavigationEventInfo
import androidx.navigationevent.compose.NavigationBackHandler
import androidx.navigationevent.compose.rememberNavigationEventState
import platform.Foundation.NSNotificationCenter
import platform.Foundation.NSOperationQueue
import platform.UIKit.UIAccessibilityIsReduceMotionEnabled
import platform.UIKit.UIAccessibilityIsVoiceOverRunning
import platform.UIKit.UIAccessibilityReduceMotionStatusDidChangeNotification

@Composable
actual fun SystemBackHandler(enabled: Boolean, onBack: () -> Unit) =
    NavigationBackHandler(rememberNavigationEventState(NavigationEventInfo.None), isBackEnabled = enabled, onBackCompleted = onBack)

@Composable
internal actual fun rememberReadsAloud(): () -> Boolean = remember { { UIAccessibilityIsVoiceOverRunning() } }

@Composable
internal actual fun screenWidthDp(): Int = LocalWindowInfo.current.containerDpSize.width.value.toInt()

@Composable
internal actual fun systemReducesMotion(): Boolean {
    val reduced = remember { mutableStateOf(UIAccessibilityIsReduceMotionEnabled()) }
    // It is a switch in Settings, and the app is still there when a person comes back from it.
    DisposableEffect(reduced) {
        val center = NSNotificationCenter.defaultCenter
        val watch = center.addObserverForName(UIAccessibilityReduceMotionStatusDidChangeNotification, null, NSOperationQueue.mainQueue) {
            reduced.value = UIAccessibilityIsReduceMotionEnabled()
        }
        onDispose { center.removeObserver(watch) }
    }
    return reduced.value
}

actual val SheetWindow: DialogProperties =
    DialogProperties(usePlatformDefaultWidth = false, usePlatformInsets = false, useSoftwareKeyboardInset = false, scrimColor = Color.Transparent)
