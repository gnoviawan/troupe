package dev.usetroupe.android.core.model.platform

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotEquals
import kotlin.test.assertTrue
import kotlin.time.Instant
import kotlinx.datetime.DayOfWeek
import kotlinx.datetime.LocalDate
import kotlinx.datetime.LocalDateTime
import kotlinx.datetime.TimeZone

class DatesTest {
    private val time = LocalDateTime(2026, 12, 24, 14, 5)
    private val american = localeOf("en-US")

    @Test
    fun writesEveryPatternOfTheApp() {
        val written = mapOf(
            "EEE" to "Thu",
            "EEEE" to "Thursday",
            "EEEEE" to "T",
            "d MMM" to "24 Dec",
            "d MMM yyyy" to "24 Dec 2026",
            "MMM d" to "Dec 24",
            "MMMM d" to "December 24",
            "MMM d, yyyy" to "Dec 24, 2026",
            "LLLL yyyy" to "December 2026",
        )
        for ((pattern, words) in written) assertEquals(words, time.formatted(pattern, american), pattern)
        assertEquals("24 Dec", time.date.formatted("d MMM", american))
    }

    @Test
    fun writesInTheWordsOfTheLocale() {
        assertEquals("24 déc.", time.formatted("d MMM", localeOf("fr-FR")))
        assertEquals("Donnerstag", time.formatted("EEEE", localeOf("de-DE")))
        assertEquals("24 Des", time.formatted("d MMM", localeOf("id-ID")))
        assertEquals("12月 2026", time.formatted("LLLL yyyy", localeOf("ja-JP")))
    }

    @Test
    fun countsInTheIsoCalendarWithPlainDigits() {
        assertEquals("24 2026 14:05", time.formatted("d yyyy HH:mm", localeOf("ar-EG")))
        assertEquals("24 2026", time.formatted("d yyyy", localeOf("th-TH")))
        assertEquals("24 2026", time.formatted("d yyyy", localeOf("fa-IR")))
    }

    @Test
    fun aDateInAnyLocaleIsInTheIsoCalendarWithPlainDigits() {
        for (tag in listOf("ar-SA", "fa-IR", "hi-IN-u-nu-deva", "en-US-u-ca-buddhist", "th-TH")) {
            for (style in DateStyle.entries) {
                val words = time.date.formatted(style, localeOf(tag))
                assertTrue("2026" in words && "24" in words, "$tag $style: $words")
                assertTrue(words.none { it.isDigit() && it !in '0'..'9' }, "$tag $style: $words")
            }
        }
    }

    @Test
    fun theSameLocaleIsEqual() {
        assertEquals(localeOf("en-US"), localeOf("en-US"))
        assertEquals(localeOf("en-US").hashCode(), localeOf("en-US").hashCode())
        assertNotEquals(localeOf("en-US"), localeOf("en-GB"))
    }

    @Test
    fun writesTheTimeOfDayAsThePhoneDoes() {
        assertEquals("14:05", time.clockTime(hours24 = true, american))
        assertEquals("2:05 PM", time.clockTime(hours24 = false, american))
        assertEquals("12:05 AM", LocalDateTime(2026, 12, 24, 0, 5).clockTime(hours24 = false, american))
        assertEquals("00:05", LocalDateTime(2026, 12, 24, 0, 5).clockTime(hours24 = true, american))
    }

    @Test
    fun writesADateInTheOrderOfTheLocale() {
        val day = LocalDate(2026, 12, 24)
        assertEquals("Dec 24, 2026", day.formatted(DateStyle.Medium, american))
        assertEquals("Thursday, December 24, 2026", day.formatted(DateStyle.Full, american))
        assertEquals("24.12.2026", day.formatted(DateStyle.Medium, localeOf("de-DE")))
        assertEquals("Donnerstag, 24. Dezember 2026", day.formatted(DateStyle.Full, localeOf("de-DE")))
    }

    @Test
    fun aRegionThatIsNotTheOneOfTheLanguageOrdersTheDate() {
        assertEquals("24 Dec 2026", time.date.formatted(DateStyle.Medium, localeOf("en-US-u-rg-gbzzzz")))
        assertEquals("2:05 PM", time.clockTime(hours24 = false, localeOf("en-US-u-rg-gbzzzz")))
        assertEquals(DayOfWeek.MONDAY, firstDayOfWeek(localeOf("en-US-u-rg-gbzzzz")))
    }

    @Test
    fun writesPartsOfASecond() {
        assertEquals("14:05:09.000", LocalDateTime(2026, 12, 24, 14, 5, 9).formatted("HH:mm:ss.SSS", american))
        for (ms in 0..999) {
            assertEquals(ms.toString().padStart(3, '0'), LocalDateTime(2026, 12, 24, 14, 5, 9, ms * 1_000_000).formatted("SSS", american))
        }
        assertEquals("59.999", LocalDateTime(2026, 12, 24, 14, 5, 59, 999_999_999).formatted("ss.SSS", american))
    }

    @Test
    fun datesBeforeTheGregorianCalendarCountBackInIt() {
        assertEquals("4 Oct 1582", LocalDate(1582, 10, 4).formatted("d MMM yyyy", american))
        assertEquals("Oct 4, 1582", LocalDate(1582, 10, 4).formatted(DateStyle.Medium, american))
        assertEquals("1 Mar 1500", LocalDate(1500, 3, 1).formatted("d MMM yyyy", american))
    }

    @Test
    fun aWeekStartsWhereTheLocaleStartsIt() {
        assertEquals(DayOfWeek.SUNDAY, firstDayOfWeek(american))
        assertEquals(DayOfWeek.MONDAY, firstDayOfWeek(localeOf("de-DE")))
        assertEquals(DayOfWeek.SATURDAY, firstDayOfWeek(localeOf("ar-EG")))
    }

    @Test
    fun readsAnInstantInAZone() {
        val at = Instant.parse("2026-12-24T18:30:00+01:00").toEpochMilliseconds()
        assertEquals(LocalDateTime(2026, 12, 24, 17, 30), localTime(at, TimeZone.UTC))
        assertEquals(LocalDateTime(2026, 12, 25, 0, 30), localTime(at, TimeZone.of("Asia/Jakarta")))
        // Summer time began at 01:00 UTC that day.
        assertEquals(LocalDateTime(2026, 3, 29, 3, 0), localTime(1_774_746_000_000, TimeZone.of("Europe/Berlin")))
    }

    @Test
    fun thePhonesOwnLocaleWritesADate() {
        assertTrue(time.formatted("d MMM", defaultLocale()).startsWith("24"))
        assertTrue(epochMillis() > 1_700_000_000_000)
    }
}
