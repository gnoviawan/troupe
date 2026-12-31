package dev.usetroupe.android.core.model.platform

import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.time.temporal.WeekFields
import kotlinx.datetime.DayOfWeek
import kotlinx.datetime.LocalDate
import kotlinx.datetime.LocalDateTime
import kotlinx.datetime.toJavaLocalDate
import kotlinx.datetime.toJavaLocalDateTime
import kotlinx.datetime.toKotlinDayOfWeek

actual typealias Locale = java.util.Locale

actual fun defaultLocale(): Locale = Locale.getDefault()

actual fun localeOf(tag: String): Locale = Locale.forLanguageTag(tag)

actual fun LocalDateTime.formatted(pattern: String, locale: Locale): String =
    DateTimeFormatter.ofPattern(pattern, locale).format(toJavaLocalDateTime())

actual fun LocalDate.formatted(style: DateStyle, locale: Locale): String =
    DateTimeFormatter.ofLocalizedDate(if (style == DateStyle.Full) FormatStyle.FULL else FormatStyle.MEDIUM)
        .withLocale(locale)
        .format(toJavaLocalDate())

actual fun firstDayOfWeek(locale: Locale): DayOfWeek = WeekFields.of(locale).firstDayOfWeek.toKotlinDayOfWeek()
