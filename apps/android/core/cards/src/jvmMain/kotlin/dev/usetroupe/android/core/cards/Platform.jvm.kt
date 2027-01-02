package dev.usetroupe.android.core.cards

import java.util.TimeZone

internal actual fun deviceOffset(at: Long): Long = TimeZone.getDefault().getOffset(at).toLong()
