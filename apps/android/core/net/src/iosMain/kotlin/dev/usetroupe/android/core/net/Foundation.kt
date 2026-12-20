@file:OptIn(ExperimentalForeignApi::class)

package dev.usetroupe.android.core.net

import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.cinterop.addressOf
import kotlinx.cinterop.usePinned
import platform.Foundation.*
import platform.posix.memcpy

internal fun ByteArray.toNSData(): NSData =
    if (isEmpty()) NSData() else usePinned { NSData.dataWithBytes(it.addressOf(0), size.toULong()) }

internal fun NSData.toByteArray(): ByteArray {
    val size = length.toInt()
    if (size == 0) return ByteArray(0)
    return ByteArray(size).apply { usePinned { memcpy(it.addressOf(0), bytes, size.toULong()) } }
}

/**
 * A session configuration that, like the Android OkHttp client, keeps no response cache, no
 * cookies and no stored credentials, so authenticated replies never reach disk.
 */
internal fun privateSessionConfiguration(): NSURLSessionConfiguration {
    val configuration = NSURLSessionConfiguration.ephemeralSessionConfiguration
    configuration.URLCache = null
    configuration.HTTPCookieStorage = null
    configuration.HTTPShouldSetCookies = false
    configuration.URLCredentialStorage = null
    return configuration
}
