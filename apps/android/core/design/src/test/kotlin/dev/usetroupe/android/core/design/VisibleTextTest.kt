package dev.usetroupe.android.core.design

import org.junit.Assert.assertEquals
import org.junit.Test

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
    fun wordsKeepTheSpacesOfTheirLanguage() {
        assertEquals("Continuer\u00A0? \u4F60\u597D\u3000\u4F60", visible("Continuer\u00A0? \u4F60\u597D\u3000\u4F60"))
        assertEquals("exe\\u202E", visible("exe\u202E"))
    }
}
