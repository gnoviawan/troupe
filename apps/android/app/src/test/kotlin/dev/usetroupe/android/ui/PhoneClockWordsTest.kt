package dev.usetroupe.android.ui

import dev.usetroupe.android.core.design.PhoneClock
import dev.usetroupe.android.feature.projects.shell.rowTime
import java.time.Instant
import java.time.ZoneOffset
import java.util.Locale
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Test

/** Every page writes a time of day as the phone's clock setting says. */
class PhoneClockWordsTest {
    private val now = ms("2026-12-20T16:00:00Z")
    private val utc = ZoneOffset.UTC

    private fun ms(at: String) = Instant.parse(at).toEpochMilli()

    @After
    fun tearDown() = PhoneClock.set(hours24 = true)

    private fun words() = listOf(
        AccountsMapping.resetTime(ms("2026-12-20T18:40:00Z"), now, utc, Locale.US),
        sinceLabel(ms("2026-12-20T14:02:00Z"), now, utc, Locale.US),
        rowTime(ms("2026-12-19T09:20:00Z"), now, utc, Locale.US),
        ShellMapping.lastSeenLong(ms("2026-12-20T09:12:00Z"), now, utc),
        TerminalMapping.exitedWhen(ms("2026-12-20T15:57:00Z"), now, utc, Locale.US),
        TerminalMapping.snapshotWhen(ms("2026-12-20T09:12:00Z"), now, utc, Locale.US),
        TerminalMapping.savedName(now, utc, Locale.US),
    )

    @Test
    fun withTwentyFourHours() {
        PhoneClock.set(hours24 = true)
        assertEquals(listOf("18:40", "14:02", "09:20", "today, 09:12", "15:57, 3m ago", "Today 09:12", "20 Dec, 16:00"), words())
    }

    @Test
    fun withTwelveHours() {
        PhoneClock.set(hours24 = false)
        assertEquals(
            listOf("6:40 PM", "2:02 PM", "9:20 AM", "today, 9:12 AM", "3:57 PM, 3m ago", "Today 9:12 AM", "20 Dec, 4:00 PM"),
            words(),
        )
    }
}
