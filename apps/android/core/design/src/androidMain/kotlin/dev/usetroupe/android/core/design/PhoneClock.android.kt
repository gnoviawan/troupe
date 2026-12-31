package dev.usetroupe.android.core.design

import android.content.Context
import android.text.format.DateFormat
import java.time.ZonedDateTime
import java.time.format.DateTimeFormatter
import java.util.Locale

fun PhoneClock.read(context: Context) = set(DateFormat.is24HourFormat(context))

/** A time of day as the phone writes it. Every time in the app comes from here. */
fun clockTime(time: ZonedDateTime, locale: Locale): String =
    DateTimeFormatter.ofPattern(if (PhoneClock.hours24.value) "HH:mm" else "h:mm a", locale).format(time)
