package dev.usetroupe.android.feature.projects

import androidx.compose.runtime.Composable

/** Reads the clipboard's text at each call; null when it holds none. */
@Composable
internal expect fun rememberClipboardText(): () -> String?
