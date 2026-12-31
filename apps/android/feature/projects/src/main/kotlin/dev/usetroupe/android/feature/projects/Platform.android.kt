package dev.usetroupe.android.feature.projects

import android.content.ClipboardManager
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext

/** The phone's own way back, while [enabled]. */
@Composable
internal fun BackHandler(enabled: Boolean = true, onBack: () -> Unit) = androidx.activity.compose.BackHandler(enabled, onBack)

/** Whether the keyboard on the screen is up; false as soon as it starts to go. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun keyboardShown(): Boolean = WindowInsets.isImeVisible

/** Reads the clipboard's text at each call; null when it holds none. */
@Composable
internal fun rememberClipboardText(): () -> String? {
    val context = LocalContext.current
    return remember(context) {
        {
            context.getSystemService(ClipboardManager::class.java)?.primaryClip
                ?.takeIf { it.itemCount > 0 }
                ?.getItemAt(0)?.coerceToText(context)?.toString()?.takeIf { it.isNotEmpty() }
        }
    }
}
