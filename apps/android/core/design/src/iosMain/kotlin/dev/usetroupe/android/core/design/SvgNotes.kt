package dev.usetroupe.android.core.design

import kotlin.concurrent.AtomicInt
import kotlin.concurrent.Volatile
import kotlinx.cinterop.addressOf
import kotlinx.cinterop.convert
import kotlinx.cinterop.reinterpret
import kotlinx.cinterop.usePinned
import platform.CoreCrypto.CC_SHA256
import platform.Foundation.NSBundle
import platform.Foundation.NSCachesDirectory
import platform.Foundation.NSFileManager
import platform.Foundation.NSSearchPathForDirectoriesInDomains
import platform.Foundation.NSUserDomainMask

/**
 * What the app was drawing when it ended. While a file from outside is drawn, a note with its hash lies in [folder];
 * one that still lies there at the next start ended the app, or was cut off by its end. That file is not tried again.
 */
internal class SvgNotes(private val folder: String) {
    private val files = NSFileManager.defaultManager
    private val left: Set<String> = files.contentsOfDirectoryAtPath(folder, null).orEmpty().map { it.toString().substringBefore('.') }.toSet()
    private val count = AtomicInt(0)

    init {
        files.createDirectoryAtPath(folder, withIntermediateDirectories = true, attributes = null, error = null)
    }

    /** What [work] gives for [svg], or null when it is one of those that were left. */
    fun <T> during(svg: String, work: () -> T?): T? {
        val hash = hashOf(svg)
        if (hash in left) return null
        // A number too, since two threads can draw the same one.
        val note = "$folder/$hash.${count.addAndGet(1)}"
        files.createFileAtPath(note, contents = null, attributes = null)
        try {
            return work()
        } finally {
            files.removeItemAtPath(note, null)
        }
    }

    companion object {
        /** Those of this version of the app: the next one may draw what this one could not. */
        @Volatile
        var ofApp: SvgNotes = SvgNotes(folderOfApp())

        private fun folderOfApp(): String {
            val all = "${NSSearchPathForDirectoriesInDomains(NSCachesDirectory, NSUserDomainMask, true).first()}/svg-notes"
            val app = NSBundle.mainBundle
            val version = listOf("CFBundleShortVersionString", "CFBundleVersion").joinToString("-") { "${app.objectForInfoDictionaryKey(it)}" }
            val files = NSFileManager.defaultManager
            for (other in files.contentsOfDirectoryAtPath(all, null).orEmpty()) if (other.toString() != version) files.removeItemAtPath("$all/$other", null)
            return "$all/$version"
        }

        fun hashOf(svg: String): String {
            val bytes = svg.encodeToByteArray()
            if (bytes.isEmpty()) return "empty"
            val hash = ByteArray(32)
            bytes.usePinned { from -> hash.usePinned { to -> CC_SHA256(from.addressOf(0), bytes.size.convert(), to.addressOf(0).reinterpret()) } }
            return hash.toHexString()
        }
    }
}
