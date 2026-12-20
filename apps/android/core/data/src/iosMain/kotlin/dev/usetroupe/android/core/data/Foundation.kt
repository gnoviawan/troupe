@file:OptIn(ExperimentalForeignApi::class)

package dev.usetroupe.android.core.data

import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.cinterop.ObjCObjectVar
import kotlinx.cinterop.addressOf
import kotlinx.cinterop.alloc
import kotlinx.cinterop.memScoped
import kotlinx.cinterop.ptr
import kotlinx.cinterop.value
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
 * `Library/Application Support/troupe`, created on first use and excluded from device backup,
 * like the Android files the backup rules exclude: a restored credential without its Keychain
 * key is useless.
 */
fun appDataDirectory(): String {
    val manager = NSFileManager.defaultManager
    val base = manager.URLForDirectory(
        directory = NSApplicationSupportDirectory,
        inDomain = NSUserDomainMask,
        appropriateForURL = null,
        create = true,
        error = null,
    )
    val directory = requireNotNull(base?.URLByAppendingPathComponent("troupe", isDirectory = true)) {
        "no Application Support directory"
    }
    manager.createDirectoryAtURL(directory, withIntermediateDirectories = true, attributes = null, error = null)
    memScoped {
        val error = alloc<ObjCObjectVar<NSError?>>()
        if (!directory.setResourceValue(NSNumber.numberWithBool(true), forKey = NSURLIsExcludedFromBackupKey, error = error.ptr)) {
            platformWarn("TroupeFiles", "could not exclude $directory from backup: ${error.value?.localizedDescription}", null)
        }
    }
    return requireNotNull(directory.path) { "Application Support has no path" }
}
