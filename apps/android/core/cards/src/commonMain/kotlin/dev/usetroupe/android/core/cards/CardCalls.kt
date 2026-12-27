package dev.usetroupe.android.core.cards

import kotlinx.serialization.Serializable

@Serializable
internal data class CardRead(val call: CardCall, val value: CardValue)

/** How a mutation stands. */
@Serializable
internal sealed interface CardWrite {
    @Serializable
    data object Runs : CardWrite

    @Serializable
    data class Done(val value: CardValue) : CardWrite

    @Serializable
    data class Failed(val why: String) : CardWrite
}

/** A read that repeats: when it is next due (null until the first tick after its answer) and how far apart. */
@Serializable
internal data class Repeat(val due: Double?, val every: Double)

/** Every call of one card so far, by statement. */
@Serializable
internal data class CardCalls(
    val reads: Map<String, CardRead> = emptyMap(),
    val writes: Map<String, CardWrite> = emptyMap(),
    /** The calls that wait for the reader or failed. */
    val held: Map<String, CardHeld> = emptyMap(),
    /** Reads to do again although nothing they ask changed. */
    val stale: Set<String> = emptySet(),
    /** What is left of a press once this statement's tool has run. */
    val rest: Map<String, CardRun> = emptyMap(),
    /** The reads that had to be allowed, so they never run again by themselves. */
    val guarded: Set<String> = emptySet(),
    val repeats: Map<String, Repeat> = emptyMap(),
) {
    /** Marks the reads that are due again. Each counts from its last answer, so a card nobody sees stops reading. */
    fun tick(now: Double): CardCalls {
        if (repeats.isEmpty()) return this
        val waiting = LinkedHashMap<String, Repeat>()
        val due = mutableSetOf<String>()
        for ((name, repeat) in repeats) {
            val at = repeat.due ?: (now + repeat.every)
            if (now < at) waiting[name] = repeat.copy(due = at) else due += name
        }
        return copy(repeats = waiting, stale = stale + due)
    }

    /** With the call of [held] ended for good, and what waited for it dropped. */
    fun stopped(held: CardHeld, why: String): CardCalls {
        val call = held.call
        return copy(
            held = this.held + (call.statement to held),
            stale = stale - call.statement,
            writes = if (call.mutation) writes + (call.statement to CardWrite.Failed(why)) else writes,
            rest = rest - call.statement,
        )
    }
}
