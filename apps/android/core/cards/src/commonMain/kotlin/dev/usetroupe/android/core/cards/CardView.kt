package dev.usetroupe.android.core.cards

import dev.usetroupe.android.core.cards.lang.decimalOf
import dev.usetroupe.android.core.cards.lang.of
import kotlinx.serialization.Serializable
import kotlin.math.floor

/** The one panel a card holds open over the page, and the program that draws it. */
@Serializable
data class CardFloat(val widget: String, val program: String)

/** One thing the reader did in a card that changes only that card. */
sealed interface CardEdit {
    /** Opened [item] of a tab strip or accordion, or closed the open one (null). */
    data class Open(val widget: String, val item: Int?) : CardEdit

    /** Moved or picked in a control. */
    data class Write(val slot: CardSlot, val value: CardValue) : CardEdit

    /** Typed in a text field: all the words it has now. */
    data class Type(val slot: CardSlot, val words: String, val typed: CardTyped = CardTyped.Text) : CardEdit

    /** Opened a list, a calendar or a popover, or closed the open one. */
    data class Float(val float: CardFloat?) : CardEdit

    /** Closed whatever is over the page, as when its chat is left. */
    data object Away : CardEdit

    /** Started a countdown at [from] seconds, or stopped it. */
    data class Count(val slot: CardSlot, val from: Double?) : CardEdit

    /** Lets the read of this statement, which failed, be asked again. */
    data class Retry(val statement: String) : CardEdit
}

/** A press on a button of [program]: its steps, or without any, sending [label]. */
@Serializable
data class CardRun(
    val card: String,
    val program: String,
    val plan: CardPlan?,
    val label: String,
    /** What the fields of the button's form hold, which goes with a message it sends. */
    val entries: List<CardEntry> = emptyList(),
    /** Whether a message waits until every field of the form is right. */
    val checks: Boolean = true,
)

/** What a press asks of the app. */
sealed interface CardAsk {
    /** Send this to the agent as the reader's message. */
    data class Send(val text: String) : CardAsk

    /** Open this address, always http or https. */
    data class OpenUrl(val url: String) : CardAsk

    data class Copy(val text: String) : CardAsk

    /**
     * Call this tool, then [CardView.answer]. Unless the reader [allowed] it, only when the tool
     * changes nothing: answer [CardReply.Asks] for one that may.
     */
    data class Call(val call: CardCall, val allowed: Boolean) : CardAsk
}

/** The card after something happened in it, and what that asks of the app, in order. */
data class CardOutcome(val view: CardView, val asks: List<CardAsk> = emptyList())

/** The card after time passed. */
data class CardTick(
    val view: CardView,
    /** Whether the card shows something new. */
    val changed: Boolean,
    /** When to call [CardView.tick] next, on the same clock. Null once nothing will change. */
    val next: Double?,
)

/**
 * What the reader did in one card and what its tools answered. What they left alone is absent and
 * draws its default. Every change gives a new view; keep the last one by the card's key.
 *
 * It is serializable, so it can outlive the process. It can hold a tool's whole answer, so keep it
 * in a file or a database rather than in a saved instance state.
 */
@ConsistentCopyVisibility
@Serializable
data class CardView internal constructor(
    internal val picks: Map<String, Int?>,
    internal val state: Map<String, CardValue>,
    internal val own: Map<String, CardValue>,
    /** What was typed in each text field, and the value those words stand for. */
    internal val texts: Map<CardSlot, Typing>,
    /** The panel that is open over the page. */
    val float: CardFloat?,
    internal val dialog: String?,
    /** The notices a press showed, by the `$name` that shows them, and when each hides. */
    internal val notices: Map<String, Double?>,
    internal val counts: Map<CardSlot, Countdown>,
    internal val tried: Set<String>,
    internal val calls: CardCalls,
    /** Whether the reader changed a value in the card, rather than only opened a part of it. */
    val touched: Boolean,
) {
    constructor() : this(
        picks = emptyMap(),
        state = emptyMap(),
        own = emptyMap(),
        texts = emptyMap(),
        float = null,
        dialog = null,
        notices = emptyMap(),
        counts = emptyMap(),
        tried = emptySet(),
        calls = CardCalls(),
        touched = false,
    )

    /** The open item of [widget], or [default] until the reader picks one. */
    fun pick(widget: String, default: Int?): Int? = if (widget in picks) picks[widget] else default

    /** What the reader entered in [slot], or null while they left it alone. */
    fun entered(slot: CardSlot): CardValue? = when (slot) {
        is CardSlot.State -> state[slot.name]
        is CardSlot.Own -> own[slot.place]
    }

    /** The words of the text field at [slot] while it holds [value]: what was typed, `1.` for one. */
    fun words(slot: CardSlot, value: CardValue): String =
        texts[slot]?.takeIf { it.stands == value }?.words ?: value.words()

    /** Whether the countdown at [slot] runs. */
    fun counts(slot: CardSlot): Boolean = slot in counts

    /** The program that draws what is open over the page, a dialog or [float]. Null when nothing is. */
    val over: String? get() = float?.program ?: dialog

    /** The calls to show under the card: those that wait for the reader, and those that failed. */
    val held: List<CardHeld> get() = calls.held.values.toList()

    /** How many mutations are out now. The reads that are out are [CardPage.needed]. */
    val running: Int get() = calls.writes.count { (name, write) -> write is CardWrite.Runs && name !in calls.held }

    fun apply(edit: CardEdit): CardView = when (edit) {
        is CardEdit.Open -> copy(picks = picks + (edit.widget to edit.item))
        is CardEdit.Write -> if (entered(edit.slot) == edit.value) {
            this
        } else {
            when (val slot = edit.slot) {
                is CardSlot.State -> copy(state = state + (slot.name to edit.value), touched = true)
                is CardSlot.Own -> copy(own = own + (slot.place to edit.value), touched = true)
            }
        }
        is CardEdit.Type -> {
            val value = edit.typed.value(edit.words)
            copy(texts = texts + (edit.slot to Typing(edit.words, value))).apply(CardEdit.Write(edit.slot, value))
        }
        is CardEdit.Float -> copy(float = edit.float, touched = true)
        CardEdit.Away -> copy(float = null, dialog = null, touched = true)
        is CardEdit.Count -> copy(
            counts = if (edit.from == null) counts - edit.slot else counts + (edit.slot to Countdown(null, edit.from)),
            touched = true,
        )
        is CardEdit.Retry -> copy(
            calls = calls.copy(held = calls.held - edit.statement, stale = calls.stale + edit.statement),
            touched = true,
        )
    }

    /**
     * Moves the card's countdowns to [now], in seconds of any clock that only goes forward, hides
     * the notices that have been read, and marks the reads that are due again.
     */
    fun tick(now: Double): CardTick {
        var next = this
        var changed = false
        for ((slot, count) in counts) {
            val due = count.due ?: (now + 1.0)
            if (now < due) {
                if (count.due == null) next = next.copy(counts = next.counts + (slot to count.copy(due = due)))
                continue
            }
            val passed = floor(now - due) + 1.0
            val left = (count.left - passed).coerceAtLeast(0.0)
            val counting = if (left > 0.0) next.counts + (slot to Countdown(due + passed, left)) else next.counts - slot
            next = next.copy(counts = counting).apply(CardEdit.Write(slot, CardValue.Num(left)))
            changed = true
        }
        for ((name, hides) in notices) {
            val due = hides ?: (now + NOTICE_SECONDS)
            if (now < due) {
                if (hides == null) next = next.copy(notices = next.notices + (name to due))
                continue
            }
            next = next.copy(notices = next.notices - name).apply(CardEdit.Write(CardSlot.State(name), CardValue.Bool(false)))
            changed = true
        }
        val ticked = calls.tick(now)
        changed = changed || ticked.repeats.size < calls.repeats.size
        next = next.copy(calls = ticked)
        val dues = next.counts.values.mapNotNull { it.due } + next.notices.values.filterNotNull() +
            next.calls.repeats.values.mapNotNull { it.due }
        return CardTick(next, changed, dues.minOrNull())
    }

    /**
     * Runs a button's steps up to the first tool it calls. `$state` changes in the view; the rest
     * is for the app. A message of a [form] with a wrong field is not sent: its fields then say why.
     */
    fun press(run: CardRun, form: CardForm? = null, world: CardWorld = CardWorld.Device): CardOutcome {
        if (form == null || !run.plan.sends()) return pressed(run, world)
        if (form.wrong && run.checks) return CardOutcome(copy(tried = tried + form.name, touched = true))
        return pressed(run.copy(entries = form.entries), world)
    }

    private fun pressed(run: CardRun, world: CardWorld): CardOutcome {
        val steps = run.plan?.steps ?: listOf(CardStep.ToAssistant(run.label))
        val opened = OpenCard.open(run.program, run.card, this, whole = true, world = world)
        val ran = opened.runtime.run(steps)
        val asks = ran.asks.mapNotNull { it.ask(run.entries) }
        var calls = calls.copy(held = calls.held - ran.again, stale = calls.stale + ran.again)
        val call = ran.call?.let { CardCall(run.card, run.program, it.statement, it.tool, it.args, mutation = true) }
        if (call != null) {
            calls = calls.copy(
                writes = calls.writes + (call.statement to CardWrite.Runs),
                held = calls.held - call.statement,
                rest = calls.rest + (call.statement to run.copy(plan = CardPlan(ran.rest))),
            )
        }
        val showing = opened.showing()
        val next = copy(
            state = opened.runtime.changed(),
            dialog = run.program.takeIf { showing.dialog },
            notices = showing.notices.associateWith { notices[it] },
            calls = calls,
            touched = true,
        )
        return CardOutcome(next, asks + listOfNotNull(call?.let { CardAsk.Call(it, allowed = false) }))
    }

    /** Takes the answer to [call]. The outcome has what the steps that waited for it ask of the app. */
    fun answer(call: CardCall, reply: CardReply, world: CardWorld = CardWorld.Device): CardOutcome {
        val name = call.statement
        val settled = calls.copy(stale = calls.stale - name, held = calls.held - name)
        if (call.mutation) return wrote(call, reply, settled, world)
        // The arguments of a read can change while it is out. Its answer is then to an old question.
        if (OpenCard.open(call.program, call.card, this, whole = true, world = world).needed.none { it.same(call) }) return CardOutcome(this)
        val read = settled.copy(repeats = settled.repeats - name)
        return CardOutcome(
            when (reply) {
                is CardReply.Done -> copy(
                    calls = read.copy(reads = read.reads + (name to CardRead(call, CardValue.of(reply.value)))),
                    touched = true,
                ).repeating(call, world)
                CardReply.Asks -> copy(
                    calls = read.copy(guarded = read.guarded + name, held = read.held + (name to CardHeld.Asks(call))),
                    touched = true,
                )
                is CardReply.Failed -> copy(calls = read.copy(held = read.held + (name to CardHeld.Failed(call, reply.why))), touched = true)
            },
        )
    }

    /** With the read of [call] due again, when the program wants that and nobody has to allow it. */
    private fun repeating(call: CardCall, world: CardWorld): CardView {
        val name = call.statement
        if (name in calls.guarded) return this
        val every = OpenCard.open(call.program, call.card, this, whole = true, world = world).runtime.refresh(name) ?: return this
        return copy(calls = calls.copy(repeats = calls.repeats + (name to Repeat(null, every.coerceIn(MIN_REFRESH, MAX_REFRESH)))))
    }

    /** Takes the answer to a mutation. [settled] are the calls without it. */
    private fun wrote(call: CardCall, reply: CardReply, settled: CardCalls, world: CardWorld): CardOutcome {
        val name = call.statement
        return when (reply) {
            is CardReply.Done -> {
                val done = CardWrite.Done(CardValue.of(reply.value))
                val next = copy(calls = settled.copy(writes = settled.writes + (name to done), rest = settled.rest - name), touched = true)
                val rest = settled.rest[name]?.takeUnless { it.plan?.steps.isNullOrEmpty() }
                if (rest == null) CardOutcome(next) else next.pressed(rest, world)
            }
            CardReply.Asks -> CardOutcome(copy(calls = settled.copy(held = settled.held + (name to CardHeld.Asks(call))), touched = true))
            is CardReply.Failed -> CardOutcome(copy(calls = settled.stopped(CardHeld.Failed(call, reply.why), reply.why), touched = true))
        }
    }

    /**
     * The reader's word on [shown], the call they read. When they allow it the outcome asks for it.
     * Nothing changes when another call has taken its place since.
     */
    fun decide(shown: CardCall, allow: Boolean): CardOutcome {
        if (calls.held[shown.statement] != CardHeld.Asks(shown)) return CardOutcome(this)
        if (!allow) return CardOutcome(copy(calls = calls.stopped(CardHeld.Declined(shown), "You did not allow it."), touched = true))
        val next = copy(calls = calls.copy(held = calls.held - shown.statement), touched = true)
        return CardOutcome(next, listOf(CardAsk.Call(shown, allowed = true)))
    }
}

/** How often a read may repeat, in seconds: no sooner than the first, and the second is as good as never. */
private const val MIN_REFRESH = 10.0
private const val MAX_REFRESH = 1e9

/** How long a notice stays. */
private const val NOTICE_SECONDS = 3.0

@Serializable
internal data class Typing(val words: String, val stands: CardValue)

/** A countdown that runs: the clock time of its next second (null until the first tick) and what is left. */
@Serializable
internal data class Countdown(val due: Double?, val left: Double)

internal fun CardTyped.value(words: String): CardValue = when (this) {
    CardTyped.Text -> CardValue.Text(words)
    CardTyped.Number -> decimalOf(words)?.let { CardValue.Num(it) } ?: CardValue.Null
}
