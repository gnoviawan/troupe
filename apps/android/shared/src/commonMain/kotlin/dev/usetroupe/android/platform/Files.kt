package dev.usetroupe.android.platform

import okio.FileSystem
import okio.IOException
import okio.Path

/** The phone's own disk, where every file of the app is. */
internal val disk: FileSystem get() = FileSystem.SYSTEM

/** What is in this folder; nothing when it is not there. */
internal fun Path.children(): List<Path> = disk.listOrNull(this).orEmpty()

internal fun Path.isFile(): Boolean = disk.metadataOrNull(this)?.isRegularFile == true

/** 0 when it is not there. */
internal fun Path.length(): Long = disk.metadataOrNull(this)?.size ?: 0

internal fun Path.readText(): String = disk.read(this) { readUtf8() }

internal fun Path.writeText(text: String) {
    disk.write(this) { writeUtf8(text) }
}

/** The app can be killed at any moment, so the file is either the old one or the whole new one. */
internal fun Path.replaceText(text: String) {
    val part = checkNotNull(parent) / "$name.part"
    part.writeText(text)
    disk.atomicMove(part, this)
}

/** With everything in it. What cannot go stays. */
internal fun Path.remove() {
    try {
        disk.deleteRecursively(this)
    } catch (_: IOException) {
        // The next clean-up tries again.
    }
}
