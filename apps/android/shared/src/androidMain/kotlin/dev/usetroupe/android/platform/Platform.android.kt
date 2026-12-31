package dev.usetroupe.android.platform

import android.graphics.BitmapFactory
import android.util.Log
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import okio.Path

internal actual val ioDispatcher: CoroutineDispatcher get() = Dispatchers.IO

internal actual fun logWarning(tag: String, message: String) {
    Log.w(tag, message)
}

internal actual fun pictureOf(bytes: ByteArray): ImageBitmap? = BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()

internal actual fun Path.setLastModified(epochMs: Long) {
    toFile().setLastModified(epochMs)
}
