package dev.usetroupe.android.core.model.platform

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlinx.datetime.LocalDate
import kotlinx.datetime.LocalDateTime
import platform.Foundation.*

/** Where iOS answers as an Android phone does and the JDK of the unit tests does not, and what only iOS can get wrong. */
class IosTest {
    @Test
    fun aHostCanHaveAnUnderscore() {
        assertEquals("my_box", parseUri("http://my_box:8188")?.host)
        assertEquals(8188, parseUri("http://my_box:8188")?.port)
        assertEquals("box_.local", parseUri("http://box_.local")?.host)
        assertNull(parseUri("http://_box")?.host)
    }

    @Test
    fun theFirstCharacterCanBeManyCodes() {
        for (whole in listOf("🇮🇩", "👩\u200D💻", "👨\u200D👩\u200D👧", "👍🏽", "❤\uFE0F")) {
            assertEquals(whole, firstCharacter(whole + "x"))
            assertEquals(whole, firstCharacter(whole + whole))
        }
    }

    @Test
    fun keywordsOfTheLocaleDoNotChangeADate() {
        val time = LocalDateTime(2026, 12, 24, 14, 5)
        for (identifier in listOf("en_US@calendar=buddhist", "en_US@numbers=deva", "en_US@calendar=islamic-umalqura;numbers=arab", "en_US@hours=h23")) {
            val locale = Locale(identifier)
            assertEquals("Dec 24, 2026", time.date.formatted(DateStyle.Medium, locale), identifier)
            assertEquals("Thursday, December 24, 2026", time.date.formatted(DateStyle.Full, locale), identifier)
            assertEquals("24 Dec 2026 2:05 PM", time.formatted("d MMM yyyy h:mm a", locale), identifier)
        }
    }

    @Test
    fun theRegionOfThePhoneOrdersTheDate() {
        for (identifier in listOf("en_US@rg=gbzzzz", "en_US@calendar=buddhist;numbers=deva;rg=gbzzzz")) {
            assertEquals("24 Dec 2026", LocalDate(2026, 12, 24).formatted(DateStyle.Medium, Locale(identifier)), identifier)
        }
    }

    @Test
    fun theZoneOfThePhoneDoesNotChangeADate() {
        val before = NSTimeZone.defaultTimeZone
        try {
            for (zone in listOf("Pacific/Kiritimati", "Pacific/Pago_Pago")) {
                NSTimeZone.setDefaultTimeZone(checkNotNull(NSTimeZone.timeZoneWithName(zone)))
                assertEquals("Dec 24, 2026", LocalDate(2026, 12, 24).formatted(DateStyle.Medium, localeOf("en-US")), zone)
                assertEquals("24 Dec 00:05", LocalDateTime(2026, 12, 24, 0, 5).formatted("d MMM HH:mm", localeOf("en-US")), zone)
            }
        } finally {
            NSTimeZone.setDefaultTimeZone(before)
        }
    }
}
