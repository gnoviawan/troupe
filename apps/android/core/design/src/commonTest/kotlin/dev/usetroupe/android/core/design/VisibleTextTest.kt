package dev.usetroupe.android.core.design

import kotlin.test.Test
import kotlin.test.assertEquals

class VisibleTextTest {
    @Test
    fun aSpaceThatIsNoneIsSpelledOutInACommand() {
        assertEquals("rm a\\u00A0b\\u3000c\\u2800d\\u202Fe\\u3164f", commandToRead("rm a\u00A0b\u3000c\u2800d\u202Fe\u3164f"))
        assertEquals("rm a\\u202Eb\\u200B", commandToRead("rm a\u202Eb\u200B"))
    }

    @Test
    fun anOrdinaryCommandReadsAsItIs() {
        val command = "cd  app &&\tbun run build\n  echo 'h\u00E9llo \u4F60\u597D \uD83D\uDE80'"
        assertEquals(command, commandToRead(command))
    }

    @Test
    fun theTimeInTheNameOfAMacsScreenshotReadsAsItIs() {
        val name = "open 'Screenshot 2026-12-28 at 3.15.02\u202FPM.png'"
        assertEquals(name, commandToRead(name))
        assertEquals("9.00\u202FAM", commandToRead("9.00\u202FAM"))
        assertEquals("rm a\\u202FPM 1\\u202Fb 1\\u202FPMs 1\\u00A0PM", commandToRead("rm a\u202FPM 1\u202Fb 1\u202FPMs 1\u00A0PM"))
    }

    @Test
    fun wordsKeepTheSpacesOfTheirLanguage() {
        assertEquals("Continuer\u00A0? \u4F60\u597D\u3000\u4F60", visible("Continuer\u00A0? \u4F60\u597D\u3000\u4F60"))
        assertEquals("exe\\u202E", visible("exe\u202E"))
        // Tag characters, beyond what one Char holds: whole sentences can hide in them.
        assertEquals("ok\\uE0041 \uD83D\uDE80", visible("ok\uDB40\uDC41 \uD83D\uDE80"))
    }
}
