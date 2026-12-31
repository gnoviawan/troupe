package dev.usetroupe.android.feature.chat.transcript.cards

import dev.usetroupe.android.core.cards.CardAsk
import dev.usetroupe.android.core.cards.CardCall
import dev.usetroupe.android.core.cards.CardReply
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** Calls a project's tool for a card of [chat]. */
fun interface CardTools {
    /**
     * [approved] only after the reader allowed this very call. Without it the host runs a tool that
     * changes nothing and answers for any other that it asks, [CardReply.Asks].
     */
    suspend fun call(chat: String, call: CardCall, approved: Boolean): CardReply
}

/**
 * The tool calls of the cards in [store]: what waits, what is out, and each answer to its card's
 * view. It lives as long as the store, so an answer finds its card after the reader left the chat.
 *
 * Main thread only, [scope] too. Nothing here is logged: arguments can hold what the reader typed.
 */
class CardToolCalls(private val store: CardStore, private val tools: CardTools, private val scope: CoroutineScope) {
    private data class Place(val card: String, val statement: String)

    private class Read(val chat: String, val call: CardCall)

    private val wanted = LinkedHashMap<Place, Read>()
    private val out = ArrayList<CardCall>()
    private val lastRead = HashMap<Place, Double>()
    private var wake: Job? = null

    /** The reads a card needs now ([dev.usetroupe.android.core.cards.CardPage.needed]). One that is out is not asked again. */
    fun read(chat: String, reads: List<CardCall>) {
        for (call in reads) wanted[call.place] = Read(chat, call)
        sendReads()
    }

    /** The call a press asks for. [then] gets what the steps that waited for its answer ask of the app. */
    fun call(chat: String, ask: CardAsk.Call, then: (CardAsk) -> Unit) {
        if (!isOut(ask.call)) send(chat, ask.call, ask.allowed, then)
    }

    private fun sendReads() {
        val now = store.clock()
        var next: Double? = null
        val waiting = wanted.entries.iterator()
        while (waiting.hasNext()) {
            val (place, read) = waiting.next()
            if (isOut(read.call)) {
                waiting.remove()
                continue
            }
            val from = lastRead[place]?.let { it + SETTLE_SECONDS } ?: now
            if (from > now) {
                next = minOf(next ?: from, from)
            } else if (out.size < MAX_OUT) {
                waiting.remove()
                lastRead[place] = now
                send(read.chat, read.call, approved = false) {}
            }
        }
        wake?.cancel()
        wake = next?.let {
            scope.launch {
                delay(((it - now) * 1000).toLong().coerceAtLeast(1))
                sendReads()
            }
        }
    }

    private fun send(chat: String, call: CardCall, approved: Boolean, then: (CardAsk) -> Unit) {
        out += call
        scope.launch {
            val reply = tools.call(chat, call, approved)
            out -= call
            store.card(call.card).answer(call, reply, store.world).forEach(then)
            sendReads()
        }
    }

    private fun isOut(call: CardCall): Boolean =
        out.any { it.card == call.card && it.statement == call.statement && it.tool == call.tool && it.args == call.args }

    private val CardCall.place get() = Place(card, statement)

    private companion object {
        /** So that a slider that is an argument asks for where it stops and not for every step. */
        const val SETTLE_SECONDS = 0.3
        const val MAX_OUT = 6
    }
}
