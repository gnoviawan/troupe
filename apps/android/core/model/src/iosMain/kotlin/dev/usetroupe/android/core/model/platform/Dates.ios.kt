package dev.usetroupe.android.core.model.platform

import kotlinx.datetime.DayOfWeek
import kotlinx.datetime.LocalDate
import kotlinx.datetime.LocalDateTime
import kotlinx.datetime.TimeZone
import kotlinx.datetime.atTime
import kotlinx.datetime.toInstant
import platform.Foundation.*

/**
 * [identifier] is the ICU form (`en_US`). The formatter gets a locale made from it and never
 * `NSLocale.currentLocale`: that one carries the phone's 12 or 24 hour choice and rewrites a pattern with it.
 */
actual class Locale internal constructor(internal val identifier: String)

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

/** Writes the date in UTC and in the ISO calendar with the digits 0 to 9, whatever the locale would take, as `java.time` does. */
private fun formatter(locale: Locale, shape: NSDateFormatter.() -> Unit) = NSDateFormatter().apply {
    val separator = if ('@' in locale.identifier) ';' else '@'
    this.locale = NSLocale(localeIdentifier = "${locale.identifier}${separator}numbers=latn")
    calendar = gregorian()
    timeZone = NSTimeZone.timeZoneForSecondsFromGMT(0)
    shape()
}

private fun NSDateFormatter.write(time: LocalDateTime): String =
    stringFromDate(NSDate.dateWithTimeIntervalSince1970(time.toInstant(TimeZone.UTC).epochSeconds.toDouble()))
