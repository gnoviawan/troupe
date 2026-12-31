package dev.usetroupe.android.core.design

import androidx.compose.runtime.Composable

/** Calls [onBack] for the system's Back while [enabled], the last one composed first: the Back gesture of Android, the swipe from the left edge of an iPhone. */
@Composable
expect fun SystemBackHandler(enabled: Boolean = true, onBack: () -> Unit)

/** Asks whether a screen reader follows the finger. */
@Composable
internal expect fun rememberReadsAloud(): () -> Boolean

/** The width of the screen, or of the app's part of it. */
@Composable
internal expect fun screenWidthDp(): Int
