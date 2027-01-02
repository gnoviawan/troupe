package dev.usetroupe.android.core.cards.functions

import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.CardWorld
import dev.usetroupe.android.core.cards.lang.CardFault
import dev.usetroupe.android.core.cards.lang.jsText
import dev.usetroupe.android.core.cards.lang.jsTrim
import kotlin.math.abs
import kotlin.math.floor
import kotlin.math.truncate

// `YYYY-MM-DD` is a day of the calendar with no time zone. A timestamp or a date with a time is an
// instant, read on the reader's clock. Days are counted from 1970-01-01 and months from January as 0.

private const val DAY = 86_400_000.0

/** The furthest day from 1970 that JavaScript can hold. */
private const val LAST_DAY = 1e8

private val MONTHS = listOf(
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December",
)
private val WEEKDAYS = listOf("Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday")

internal fun Args.dateFunction(name: String): CardValue? {
    fun day(name: String) = dayOf(world, value(name)) ?: throw noDate(value(name))
    return when (name) {
        "Now" -> {
            val now = floor(world.now)
            CardValue.Text("${iso(floor(now / DAY))}T${timeOf(now.mod(DAY).toInt())}Z")
        }
        "Today" -> CardValue.Text(iso(localDay(world, world.now)))
        "FormatDate" -> CardValue.Text(shown(world, value("date"), text("style") ?: "date"))
        "AddDays" -> CardValue.Text(iso(day("date") + truncate(number("days"))))
        "AddMonths" -> {
            val from = civil(day("date"))
            val month = from.month + truncate(number("months"))
            val last = civil(utcDay(from.year, month + 1.0, 0.0)).day
            CardValue.Text(iso(utcDay(from.year, month, minOf(from.day, last).toDouble())))
        }
        "DaysBetween" -> CardValue.Num(day("to") - day("from"))
        "MonthsBetween" -> {
            val from = civil(day("from"))
            val to = civil(day("to"))
            val months = (to.year - from.year) * 12 + to.month - from.month
            val short = if (months > 0 && to.day < from.day) 1 else if (months < 0 && to.day > from.day) -1 else 0
            CardValue.Num((months - short).toDouble())
        }
        "StartOf" -> CardValue.Text(iso(startOf(day("date"), words("unit"))))
        else -> null
    }
}

/** The first day of [day]'s week (from Monday), month or year, or [day] itself for any other unit. */
internal fun startOf(day: Double, unit: String): Double {
    val date = civil(day)
    return when (unit) {
        "week" -> day - (weekday(day) + 6) % 7
        "month" -> utcDay(date.year, date.month.toDouble(), 1.0)
        "year" -> utcDay(date.year, 0.0, 1.0)
        else -> day
    }
}

/** The start of the period after the one that starts on [start]. */
internal fun nextPeriod(start: Double, unit: String): Double = when (unit) {
    "week" -> start + 7.0
    "month" -> civil(start).let { utcDay(it.year, it.month + 1.0, 1.0) }
    else -> start + 1.0
}

/** [value]'s day on the reader's calendar, or null when it is no date. */
internal fun dayOf(world: CardWorld, value: CardValue): Double? = when (val date = parsed(world, value)) {
    is Date.Day -> date.day
    is Date.Instant -> localDay(world, date.at)
    null -> null
}

private fun noDate(value: CardValue) = CardFault("invalid date \"${jsText(value)}\"")

private sealed interface Date {
    class Day(val day: Double) : Date

    /** In milliseconds since 1970. */
    class Instant(val at: Double) : Date
}

private fun parsed(world: CardWorld, value: CardValue): Date? {
    val at = when (value) {
        is CardValue.Num -> truncate(value.value)
        is CardValue.Text -> {
            val text = jsTrim(value.value)
            val parts = text.split('-').takeIf { it.size == 3 }
            val year = parts?.let { exactly(it[0], 4) }
            val month = parts?.let { exactly(it[1], 2) }
            val date = parts?.let { exactly(it[2], 2) }
            if (year != null && month != null && date != null) {
                val day = utcDay(year.toLong(), month - 1.0, date)
                val real = civil(day)
                return if (real.month + 1.0 == month && real.day.toDouble() == date) Date.Day(day) else null
            }
            isoInstant(world, text) ?: writtenInstant(world, text)
        }
        else -> null
    }
    return at?.takeIf { abs(it) <= LAST_DAY * DAY }?.let { Date.Instant(it) }
}

/** [text] as a number of exactly [length] digits. */
private fun exactly(text: String, length: Int): Double? = if (text.length == length) digits(text) else null

/**
 * `2026-10-09T21:30:00Z` and its shorter forms: to the minute or the month, with an offset, or with
 * none for the reader's clock.
 */
private fun isoInstant(world: CardWorld, text: String): Double? {
    val split = text.indexOfAny(charArrayOf('T', 't', ' '))
    val parts = (if (split < 0) text else text.substring(0, split)).split('-')
    if (parts.size > 3) return null
    val year = exactly(parts[0], 4) ?: return null
    val month = if (parts.size > 1) exactly(parts[1], 2)?.takeIf { it in 1.0..12.0 } ?: return null else 1.0
    val day = if (parts.size > 2) exactly(parts[2], 2)?.takeIf { it in 1.0..31.0 } ?: return null else 1.0
    val midnight = (daysFrom(year.toLong(), month.toInt() - 1) + day - 1.0) * DAY
    if (split < 0) return midnight
    val time = text.substring(split + 1)
    if (time.endsWith('Z') || time.endsWith('z')) return clockTime(time.dropLast(1))?.let { midnight + it }
    val sign = time.lastIndexOfAny(charArrayOf('+', '-'))
    if (sign < 0) return clockTime(time)?.let { localInstant(world, midnight + it) }
    val offset = time.substring(sign + 1).split(':', limit = 2).takeIf { it.size == 2 } ?: return null
    val minutes = (exactly(offset[0], 2) ?: return null) * 60.0 + (exactly(offset[1], 2) ?: return null)
    val at = midnight + (clockTime(time.substring(0, sign)) ?: return null)
    return at - (if (time[sign] == '-') -minutes else minutes) * 60_000.0
}

/** `21:30`, `21:30:00` or `21:30:59.987`, in milliseconds. 24:00 ends the day. */
private fun clockTime(text: String): Double? {
    val parts = text.split(':')
    if (parts.size !in 2..3) return null
    val hours = digits(parts[0])?.takeIf { it <= 24.0 } ?: return null
    val minutes = exactly(parts[1], 2)?.takeIf { it < 60.0 } ?: return null
    var at = hours * 3_600_000.0 + minutes * 60_000.0
    if (parts.size == 3) {
        val seconds = exactly(parts[2].substringBefore('.'), 2)?.takeIf { it < 60.0 } ?: return null
        val rest = parts[2].substringAfter('.', "0")
        digits(rest) ?: return null
        // To the thousandth, the rest cut off.
        at += seconds * 1000.0 + rest.take(3).padEnd(3, '0').toInt()
    }
    return at.takeIf { it <= DAY }
}

private fun named(names: List<String>, word: String): Int? =
    if (word.length < 3) null else names.indexOfFirst { it.lowercase().startsWith(word) }.takeIf { it >= 0 }

/**
 * The dates people write: `Oct 9, 2026`, `October 9, 2026 9:30 PM`, `Fri, 09 Oct 2026 21:30:00 GMT`,
 * `10/09/2026` and `2026/10/09`.
 */
private fun writtenInstant(world: CardWorld, text: String): Double? {
    var month: Double? = null
    var numbers = ArrayList<Double>()
    var time = 0.0
    var afternoon: Boolean? = null
    var utc = false
    for (word in wordsOf(text, also = ',')) {
        val lower = word.trimEnd('.').lowercase()
        val slashed = word.split('/')
        val monthName = named(MONTHS, lower)
        when {
            monthName != null -> month = monthName.toDouble()
            lower == "am" || lower == "pm" -> afternoon = lower == "pm"
            lower == "gmt" || lower == "utc" || lower == "z" -> utc = true
            ':' in word -> time = clockTime(word) ?: return null
            slashed.size == 3 -> {
                val (y, m, d) = if (slashed[0].length == 4) slashed else listOf(slashed[2], slashed[0], slashed[1])
                month = (digits(m) ?: return null) - 1.0
                numbers = arrayListOf(digits(d) ?: return null, exactly(y, 4) ?: return null)
            }
            named(WEEKDAYS, lower) == null -> numbers += digits(word) ?: return null
        }
    }
    if (numbers.size != 2 || month == null) return null
    val (day, year) = numbers
    // No year past 1e8 days is a date, and a longer one would not fit.
    if (day !in 1.0..31.0 || month !in 0.0..11.0 || year !in 1000.0..1e6) return null
    if (afternoon != null) {
        val hour = floor(time / 3_600_000.0)
        if (hour !in 1.0..12.0) return null
        time += 3_600_000.0 * ((if (afternoon) 12.0 else 0.0) - (if (hour == 12.0) 12.0 else 0.0))
    }
    val at = (daysFrom(year.toLong(), month.toInt()) + day - 1.0) * DAY + time
    return if (utc) at else localInstant(world, at)
}

/**
 * The instant the reader's clock shows [at] (milliseconds as if it were UTC). A time the clock skips
 * or shows twice counts by the offset from before the change.
 */
private fun localInstant(world: CardWorld, at: Double): Double {
    val before = world.offset(at - DAY)
    val after = world.offset(at + DAY)
    return if (world.offset(at - before) != before && world.offset(at - after) == after) at - after else at - before
}

internal fun localDay(world: CardWorld, at: Double): Double = floor((at + world.offset(at)) / DAY)

/** `21:30:00.000` of the milliseconds since midnight. */
private fun timeOf(at: Int): String {
    fun two(n: Int) = n.toString().padStart(2, '0')
    return "${two(at / 3_600_000)}:${two(at / 60_000 % 60)}:${two(at / 1000 % 60)}.${(at % 1000).toString().padStart(3, '0')}"
}

private fun shown(world: CardWorld, value: CardValue, style: String): String {
    val at = when (val date = parsed(world, value)) {
        is Date.Day -> date.day * DAY
        is Date.Instant -> date.at + world.offset(date.at)
        null -> throw noDate(value)
    }
    val day = floor(at / DAY)
    val date = civil(day)
    val month = MONTHS[date.month]
    val short = month.take(3)
    val minute = (at.mod(DAY) / 60_000.0).toInt()
    val time = "${(minute / 60 + 11) % 12 + 1}:${(minute % 60).toString().padStart(2, '0')} ${if (minute < 720) "AM" else "PM"}"
    return when (style) {
        "short" -> "$short ${date.day}"
        "long" -> "${WEEKDAYS[weekday(day)]}, $month ${date.day}, ${date.year}"
        "weekday" -> WEEKDAYS[weekday(day)].take(3)
        "month" -> "$short ${date.year}"
        "time" -> time
        "datetime" -> "$short ${date.day}, $time"
        "iso" -> iso(day)
        else -> "$short ${date.day}, ${date.year}"
    }
}

/** 0 for Sunday. */
private fun weekday(day: Double): Int = (day + 4.0).mod(7.0).toInt()

/** `YYYY-MM-DD`, for a day that JavaScript can hold and write in four digits. */
internal fun iso(day: Double): String {
    val date = civil(day)
    if (date.year !in 0..9999 || !(abs(day) <= LAST_DAY)) throw CardFault("the date is out of range")
    fun padded(n: Any, length: Int) = n.toString().padStart(length, '0')
    return "${padded(date.year, 4)}-${padded(date.month + 1, 2)}-${padded(date.day, 2)}"
}

/**
 * The day [date] of a [month] of [year]. Both may be past the end of the year or the month. As in
 * JavaScript, years 0 to 99 are 1900 to 1999.
 */
private fun utcDay(year: Long, month: Double, date: Double): Double {
    if (!(abs(month) <= 1e7)) throw CardFault("the date is out of range")
    val full = (if (year in 0..99) year + 1900 else year) + floor(month / 12.0).toLong()
    return daysFrom(full, month.mod(12.0).toInt()) + date - 1.0
}

private fun daysFrom(year: Long, month: Int): Double {
    // Years from March, so that a leap day is a year's last.
    val y = if (month < 2) year - 1 else year
    val m = if (month < 2) month + 10 else month - 2
    return (365 * y + y.floorDiv(4L) - y.floorDiv(100L) + y.floorDiv(400L) + (153 * m + 2) / 5 - 719_468).toDouble()
}

private class Civil(val year: Long, val month: Int, val day: Int)

private fun civil(day: Double): Civil {
    val z = day.coerceIn(-1.1e8, 1.1e8).toLong() + 719_468
    val era = z.floorDiv(146_097L)
    val ofEra = z.mod(146_097L)
    val yearOfEra = (ofEra - ofEra / 1460 + ofEra / 36_524 - ofEra / 146_096) / 365
    val ofYear = (ofEra - (365 * yearOfEra + yearOfEra / 4 - yearOfEra / 100)).toInt()
    val m = (5 * ofYear + 2) / 153
    return Civil(
        year = yearOfEra + era * 400 + if (m < 10) 0 else 1,
        month = if (m < 10) m + 2 else m - 10,
        day = ofYear - (153 * m + 2) / 5 + 1,
    )
}
