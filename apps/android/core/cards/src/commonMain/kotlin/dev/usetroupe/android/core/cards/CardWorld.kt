package dev.usetroupe.android.core.cards

import kotlin.random.Random
import kotlin.time.Clock

/**
 * What a program's functions read besides their arguments: the clock, the reader's time zone and
 * chance. A preview or a screenshot test passes its own, so that the card draws the same each time.
 */
interface CardWorld {
    /** Milliseconds since 1970. */
    val now: Double

    /** What the reader's clock adds to UTC at the instant [at], in milliseconds. */
    fun offset(at: Double): Double

    /** From 0 up to 1. */
    fun random(): Double

    /** The phone's own. */
    object Device : CardWorld {
        override val now: Double get() = Clock.System.now().toEpochMilliseconds().toDouble()

        override fun offset(at: Double): Double = deviceOffset(at.toLong()).toDouble()

        override fun random(): Double = Random.nextDouble()
    }
}

/** What the device's time zone adds to UTC at [at], both in milliseconds. */
internal expect fun deviceOffset(at: Long): Long
