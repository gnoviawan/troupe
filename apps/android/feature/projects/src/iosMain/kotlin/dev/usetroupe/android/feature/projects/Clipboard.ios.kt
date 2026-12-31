package dev.usetroupe.android.feature.projects

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import platform.UIKit.UIPasteboard

@Composable
internal actual fun rememberClipboardText(): () -> String? =
    remember { { UIPasteboard.generalPasteboard.string?.takeIf { it.isNotEmpty() } } }
