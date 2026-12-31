package dev.usetroupe.android.feature.projects.shell

import java.time.ZoneId
import java.util.Locale
import kotlinx.datetime.toKotlinTimeZone

/** For the callers in `:app` that still have a `java.time` zone. It goes when they have moved to `kotlinx-datetime`. */
fun rowTime(at: Long, now: Long, zone: ZoneId, locale: Locale): String = rowTime(at, now, zone.toKotlinTimeZone(), locale)
