package dev.usetroupe.spike.shared

import kotlinx.cinterop.BetaInteropApi
import kotlinx.cinterop.ExperimentalForeignApi
import platform.Foundation.NSDate
import platform.Foundation.NSDocumentDirectory
import platform.Foundation.NSSearchPathForDirectoriesInDomains
import platform.Foundation.NSString
import platform.Foundation.NSUTF8StringEncoding
import platform.Foundation.NSUserDomainMask
import platform.Foundation.create
import platform.Foundation.timeIntervalSince1970
import platform.Foundation.writeToFile

/**
 * Writes the wall-clock time of the first frame that shows project rows to
 * `Documents/launch-marker.txt`. The simulator shares the Mac's clock, so the CI script that ran
 * `simctl launch` subtracts its own start time from this value (scripts/launch_times.py).
 */
object LaunchMarker {
    private var written = false

    @OptIn(BetaInteropApi::class, ExperimentalForeignApi::class)
    fun firstFrame(variant: String) {
        if (written) return
        written = true
        val now = NSDate().timeIntervalSince1970
        val dir = NSSearchPathForDirectoriesInDomains(NSDocumentDirectory, NSUserDomainMask, true).first() as String
        NSString.create(string = "$now $variant\n").writeToFile("$dir/launch-marker.txt", true, NSUTF8StringEncoding, null)
    }
}
