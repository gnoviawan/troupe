package dev.usetroupe.android.core.design

import platform.Foundation.NSDateFormatter
import platform.Foundation.NSLocale
import platform.Foundation.currentLocale

/** An iPhone tells it by whether its own pattern for an hour has the half of the day in it. */
fun PhoneClock.read() = set(NSDateFormatter.dateFormatFromTemplate("j", 0u, NSLocale.currentLocale)?.contains('a') != true)
