package dev.usetroupe.android.core.design

import android.content.Context
import android.text.format.DateFormat

fun PhoneClock.read(context: Context) = set(DateFormat.is24HourFormat(context))
