package dev.usetroupe.android.core.design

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
import platform.Foundation.NSUUID
import platform.Foundation.NSUserDomainMask

/**
 * What the app was drawing when it ended; one of these for each start of the app. While a file from outside is drawn, a
 * note named `hash.start.id` lies in [folder]; one that still lies there at the next start ended the app, or was cut off
 * by its end. That can happen once to any file, so after two such ends it is not tried again. Two threads can draw the
 * same file, so notes of one start count once.
 */
internal class SvgNotes(private val folder: String) {
    private val files = NSFileManager.defaultManager
    private val start = NSUUID().UUIDString
    private val given: Set<String> =
        files.contentsOfDirectoryAtPath(folder, null).orEmpty().map { it.toString().substringBeforeLast('.') }.distinct()
            .groupingBy { it.substringBefore('.') }.eachCount().filterValues { it >= 2 }.keys

    init {
        files.createDirectoryAtPath(folder, withIntermediateDirectories = true, attributes = null, error = null)
    }

    /** What [work] gives for [svg], or null when it is given up. */
    fun <T> during(svg: String, work: () -> T?): T? {
        val hash = hashOf(svg)
        if (hash in given) return null
        val note = "$folder/$hash.$start.${NSUUID().UUIDString}"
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
