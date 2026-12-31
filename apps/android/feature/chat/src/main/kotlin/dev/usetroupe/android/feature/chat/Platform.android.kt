package dev.usetroupe.android.feature.chat

import android.view.accessibility.AccessibilityManager
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.imeAnimationTarget
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import dev.usetroupe.android.core.model.platform.Locale
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers

/** For work that waits for a disk or takes the processor for long. */
internal val ioDispatcher: CoroutineDispatcher = Dispatchers.IO

/** The phone's own way back, while [enabled]. */
@Composable
internal fun BackHandler(enabled: Boolean = true, onBack: () -> Unit) = androidx.activity.compose.BackHandler(enabled, onBack)

/** Whether the keyboard on the screen is up; false as soon as it starts to go. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun keyboardShown(): Boolean = WindowInsets.isImeVisible

/** The room the keyboard takes once it is where it moves to. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun keyboardGoal(): WindowInsets = WindowInsets.imeAnimationTarget

/** The language and region the phone writes dates in. */
@Composable
internal fun phoneLocale(): Locale = LocalConfiguration.current.locales[0]

/** Whether the phone reads the screen aloud now, at each call. */
@Composable
internal fun rememberReadsAloud(): () -> Boolean {
    val context = LocalContext.current
    val reader = remember(context) { context.getSystemService(AccessibilityManager::class.java) }
    return remember(reader) { { reader?.isTouchExplorationEnabled == true } }
}
