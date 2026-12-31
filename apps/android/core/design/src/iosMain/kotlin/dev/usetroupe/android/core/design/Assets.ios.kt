package dev.usetroupe.android.core.design

import androidx.compose.runtime.Composable
import kotlinx.cinterop.addressOf
import kotlinx.cinterop.usePinned
import platform.Foundation.NSBundle
import platform.Foundation.NSData
import platform.Foundation.NSString
import platform.Foundation.NSUTF8StringEncoding
import platform.Foundation.dataWithContentsOfFile
import platform.Foundation.stringWithContentsOfFile
import platform.posix.memcpy

/**
 * Where the files of this module are. The app carries `src/androidMain/assets/agent-icons` and
 * `src/androidMain/res/font` as folders (`apps/ios/project.yml`), so both phones draw the same files.
 */
internal object AppFiles {
    private val bundle = NSBundle.mainBundle.resourcePath.orEmpty()

    /** The folder that holds `agent-icons`. A test points it at the sources. */
    var assets: String = bundle

    /** The folder of the font files. */
    var fonts: String = "$bundle/font"
}

private val bundled = Assets { path -> NSString.stringWithContentsOfFile("${AppFiles.assets}/$path", NSUTF8StringEncoding, null) }

@Composable
internal actual fun rememberAssets(): Assets = bundled

internal fun bundledAssets(): Assets = bundled

internal fun fontBytes(name: String): ByteArray =
    checkNotNull(NSData.dataWithContentsOfFile("${AppFiles.fonts}/$name")) { "$name is not in the app" }.toByteArray()

internal fun NSData.toByteArray(): ByteArray = ByteArray(length.toInt()).also { copy ->
    if (copy.isNotEmpty()) copy.usePinned { memcpy(it.addressOf(0), bytes, length) }
}
