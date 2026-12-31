package dev.usetroupe.android.platform

import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.ImageBitmap
import kotlinx.coroutines.CoroutineDispatcher
import okio.Path

/** For work that waits for a disk or a network. */
internal expect val ioDispatcher: CoroutineDispatcher

/** A line in the phone's own log. Never what a secret holds. */
internal expect fun logWarning(tag: String, message: String)

/** The picture in [bytes] at its own size; null when it is none the phone can draw. */
internal expect fun pictureOf(bytes: ByteArray): ImageBitmap?

/** Says that this file was changed at [epochMs]. */
internal expect fun Path.setLastModified(epochMs: Long)

/** Hears the system's way back while [enabled]. A phone without one never calls it. */
@Composable
internal expect fun OnSystemBack(enabled: Boolean, onBack: () -> Unit)

/** The system's question whether the app may show notifications; [onAnswer] when it was answered. */
@Composable
internal expect fun rememberNotificationQuestion(onAnswer: () -> Unit): () -> Unit
