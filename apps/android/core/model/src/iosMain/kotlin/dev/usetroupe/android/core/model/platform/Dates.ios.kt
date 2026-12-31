package dev.usetroupe.android.core.model.platform

import kotlinx.datetime.DayOfWeek
import kotlinx.datetime.LocalDate
import kotlinx.datetime.LocalDateTime
import kotlinx.datetime.TimeZone
import kotlinx.datetime.atTime
import kotlinx.datetime.toInstant
import platform.Foundation.*

/**
 * [identifier] is `en_US` from the phone and `en-US` from a tag. The formatter gets a locale made from it and never
 * `NSLocale.currentLocale`: that one carries the phone's 12 or 24 hour choice and rewrites a pattern with it.
 */
actual class Locale internal constructor(internal val identifier: String) {
    override fun equals(other: Any?): Boolean = other is Locale && other.identifier == identifier

    override fun hashCode(): Int = identifier.hashCode()

    override fun toString(): String = identifier
}

actual fun defaultLocale(): Locale = Locale(NSLocale.currentLocale.localeIdentifier)

actual fun localeOf(tag: String): Locale = Locale(NSLocale.canonicalLocaleIdentifierFromString(tag))

actual fun LocalDateTime.formatted(pattern: String, locale: Locale): String = formatter(locale) { dateFormat = pattern }.write(this)

actual fun LocalDate.formatted(style: DateStyle, locale: Locale): String = formatter(locale) {
    dateStyle = if (style == DateStyle.Full) NSDateFormatterFullStyle else NSDateFormatterMediumStyle
    timeStyle = NSDateFormatterNoStyle
}.write(atTime(0, 0))

actual fun firstDayOfWeek(locale: Locale): DayOfWeek {
    val calendar = gregorian()
    calendar.locale = NSLocale(localeIdentifier = locale.identifier)
    // 1 is Sunday.
    return DayOfWeek.entries[(calendar.firstWeekday.toInt() + 5) % 7]
}

private fun gregorian(): NSCalendar = checkNotNull(NSCalendar.calendarWithIdentifier(NSCalendarIdentifierGregorian))
    .apply { timeZone = utc }

private val utc = NSTimeZone.timeZoneForSecondsFromGMT(0)

/**
 * Writes the date in UTC and in the ISO calendar with the digits 0 to 9, whatever the locale would take, as `java.time`
 * does. Of its other choices only the region stays: a phone in English with the region United Kingdom has
 * `en_US@rg=gbzzzz` and writes `24 Dec 2026`.
 */
private fun formatter(locale: Locale, shape: NSDateFormatter.() -> Unit) = NSDateFormatter().apply {
    val language = locale.identifier.substringBefore('@').substringBefore("-u-")
    val region = REGION.find(locale.identifier)?.let { ";rg=" + it.groupValues[1] }.orEmpty()
    this.locale = NSLocale(localeIdentifier = "$language@calendar=gregorian;numbers=latn$region")
    calendar = gregorian()
    timeZone = utc
    // `java.time` counts back before 1582 without the old calendar.
    gregorianStartDate = NSDate.distantPast
    shape()
}

/** `rg` as the phone writes it in a locale, and as a tag does. */
private val REGION = Regex("\\brg[=-]([a-z]{2}zzzz)")

/** In whole milliseconds, as Java cuts them: the formatter rounds. */
private fun NSDateFormatter.write(time: LocalDateTime): String =
    stringFromDate(NSDate.dateWithTimeIntervalSince1970(time.toInstant(TimeZone.UTC).epochSeconds + time.nanosecond / 1_000_000 / 1000.0))
