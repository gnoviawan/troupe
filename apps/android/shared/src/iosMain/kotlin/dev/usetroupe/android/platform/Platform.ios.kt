package dev.usetroupe.android.platform

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.toComposeImageBitmap
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import okio.Path
import org.jetbrains.skia.Image
import platform.Foundation.NSDate
import platform.Foundation.NSFileManager
import platform.Foundation.NSFileModificationDate
import platform.Foundation.NSLog
import platform.Foundation.dateWithTimeIntervalSince1970
import platform.UserNotifications.UNAuthorizationOptionAlert
import platform.UserNotifications.UNAuthorizationOptionBadge
import platform.UserNotifications.UNAuthorizationOptionSound
import platform.UserNotifications.UNUserNotificationCenter
import platform.darwin.dispatch_async
import platform.darwin.dispatch_get_main_queue

internal actual val ioDispatcher: CoroutineDispatcher get() = Dispatchers.IO

internal actual fun logWarning(tag: String, message: String) {
    // The text is a format to NSLog.
    NSLog("$tag: $message".replace("%", "%%"))
}

internal actual fun pictureOf(bytes: ByteArray): ImageBitmap? = try {
    Image.makeFromEncoded(bytes).toComposeImageBitmap()
} catch (_: IllegalArgumentException) {
    null
}

internal actual fun Path.setLastModified(epochMs: Long) {
    val changed = NSDate.dateWithTimeIntervalSince1970(epochMs / 1000.0)
    NSFileManager.defaultManager.setAttributes(mapOf<Any?, Any?>(NSFileModificationDate to changed), ofItemAtPath = toString(), error = null)
}

/** Nothing: an iPhone goes back with the swipe, which `NavDisplay` hears itself, and there is none on a first screen. */
@Composable
internal actual fun OnSystemBack(enabled: Boolean, onBack: () -> Unit) = Unit

@Composable
internal actual fun rememberNotificationQuestion(onAnswer: () -> Unit): () -> Unit {
    val answered by rememberUpdatedState(onAnswer)
    return remember {
        {
            val options = UNAuthorizationOptionAlert or UNAuthorizationOptionBadge or UNAuthorizationOptionSound
            UNUserNotificationCenter.currentNotificationCenter().requestAuthorizationWithOptions(options) { _, _ ->
                dispatch_async(dispatch_get_main_queue()) { answered() }
            }
        }
    }
}
