package dev.usetroupe.android.core.model.platform

import kotlin.time.Clock
import kotlin.time.Instant
import kotlinx.datetime.DayOfWeek
import kotlinx.datetime.LocalDate
import kotlinx.datetime.LocalDateTime
import kotlinx.datetime.TimeZone
import kotlinx.datetime.atTime
import kotlinx.datetime.toLocalDateTime

/** The language and region that words are written in: `java.util.Locale` on the JVM, so Android callers pass theirs as it is. */
expect class Locale

/** The phone's own. */
expect fun defaultLocale(): Locale

/** From a BCP 47 tag such as `en-US`. */
expect fun localeOf(tag: String): Locale

/** Wall-clock milliseconds since the epoch. */
fun epochMillis(): Long = Clock.System.now().toEpochMilliseconds()

/** What a clock and a calendar in [zone] show at [epochMs]. */
fun localTime(epochMs: Long, zone: TimeZone = TimeZone.currentSystemDefault()): LocalDateTime =
    Instant.fromEpochMilliseconds(epochMs).toLocalDateTime(zone)

/** `java.time.DateTimeFormatter.ofPattern(pattern, locale)`: `d MMM` is `24 Dec`. The numbers are always 0 to 9. No `[` for an optional part. */
expect fun LocalDateTime.formatted(pattern: String, locale: Locale): String

/** [formatted] for a pattern without a time of day. */
fun LocalDate.formatted(pattern: String, locale: Locale): String = atTime(0, 0).formatted(pattern, locale)

/** `java.time.format.FormatStyle`, for a date in the order its locale has. */
enum class DateStyle {
    /** `Dec 24, 2026` */
    Medium,

    /** `Thursday, December 24, 2026` */
    Full,
}

expect fun LocalDate.formatted(style: DateStyle, locale: Locale): String

/** `14:20`, or `2:20 PM` when the phone does not use [hours24]. */
fun LocalDateTime.clockTime(hours24: Boolean, locale: Locale): String = formatted(if (hours24) "HH:mm" else "h:mm a", locale)

/** The day a week starts with. */
expect fun firstDayOfWeek(locale: Locale): DayOfWeek
