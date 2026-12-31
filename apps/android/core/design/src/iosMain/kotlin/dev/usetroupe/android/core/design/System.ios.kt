package dev.usetroupe.android.core.design

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.window.DialogProperties
import androidx.navigationevent.NavigationEventInfo
import androidx.navigationevent.compose.NavigationBackHandler
import androidx.navigationevent.compose.rememberNavigationEventState
import platform.UIKit.UIAccessibilityIsReduceMotionEnabled
import platform.UIKit.UIAccessibilityIsVoiceOverRunning

@Composable
actual fun SystemBackHandler(enabled: Boolean, onBack: () -> Unit) =
    NavigationBackHandler(rememberNavigationEventState(NavigationEventInfo.None), isBackEnabled = enabled, onBackCompleted = onBack)

@Composable
internal actual fun rememberReadsAloud(): () -> Boolean = remember { { UIAccessibilityIsVoiceOverRunning() } }

@Composable
internal actual fun screenWidthDp(): Int = LocalWindowInfo.current.containerDpSize.width.value.toInt()

@Composable
internal actual fun systemReducesMotion(): Boolean = remember { UIAccessibilityIsReduceMotionEnabled() }

actual val SheetWindow: DialogProperties =
    DialogProperties(usePlatformDefaultWidth = false, usePlatformInsets = false, useSoftwareKeyboardInset = false, scrimColor = Color.Transparent)
