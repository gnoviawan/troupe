package dev.usetroupe.android.core.design

/*
 * What an SVG from outside may ask of the phone. Nothing can stop Skia once it draws, and a full stack or a full
 * memory ends the app, so a file is refused before Skia sees it:
 * - a cap on what comes in: [MOST_CHARS], [MOST_TAGS], [MOST_VALUE], [MAX_DEPTH], and in the sheet MOST_CSS and MOST_STEPS;
 * - [skiaSvg] writes a new, flat file: copies written out, no reference that leads to another, no dashes, no
 *   clips, no long path, only attributes it knows. What Skia has to do then grows with what was paid for it;
 * - one [SvgMeter] for the way there. Whoever compares, copies or writes something takes it from the meter at that
 *   moment. Nothing is worked out ahead, so there is no sum that a file could get past.
 * On a desktop the worst such file takes some seconds at 2048 pixels, and one or two as an icon. So it is always
 * drawn aside from the screen. The bundled logos stay under 17,000 characters and 300 tags.
 */

/** The file asks for more than any icon or drawing needs. It is refused, and the usual stand-in shows. */
internal class TooMuch : Exception("too much work")

internal class SvgMeter {
    private var left = 2_000_000

    fun spend(units: Int) {
        if (units > left) throw TooMuch()
        left -= units
    }

    /** What [work] took. */
    inline fun spentOn(work: () -> Unit): Int {
        val before = left
        work()
        return before - left
    }
}

/** For each character of a number that is read. It takes about as long as to write one. */
internal const val NUMBER_WORK = 8

internal const val MOST_CHARS = 256 * 1024

internal const val MOST_TAGS = 5_000

/** Of one attribute. Skia sorts the edges of a path in each line of pixels, so its time grows with the square of the length. */
internal const val MOST_VALUE = 20_000

/** Deeper than any drawing. All that walks the tree calls itself, and the thread it runs on has a small stack. */
internal const val MAX_DEPTH = 64
