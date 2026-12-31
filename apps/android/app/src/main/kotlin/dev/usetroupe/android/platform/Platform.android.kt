package dev.usetroupe.android.platform

import android.graphics.BitmapFactory
import android.util.Log
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import okio.Path

/** For work that waits for a disk or a network. */
internal val ioDispatcher: CoroutineDispatcher get() = Dispatchers.IO

/** A line in the phone's own log. Never what a secret holds. */
internal fun logWarning(tag: String, message: String) {
    Log.w(tag, message)
}

/** The picture in [bytes] at its own size; null when it is none the phone can draw. */
internal fun pictureOf(bytes: ByteArray): ImageBitmap? = BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()

/** Says that this file was changed at [epochMs]. */
internal fun Path.setLastModified(epochMs: Long) {
    toFile().setLastModified(epochMs)
}
