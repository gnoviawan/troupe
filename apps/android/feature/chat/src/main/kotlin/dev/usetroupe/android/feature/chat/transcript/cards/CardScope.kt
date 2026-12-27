package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.cards.CardAsk
import dev.usetroupe.android.core.cards.CardCall
import dev.usetroupe.android.core.cards.CardEdit
import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardField
import dev.usetroupe.android.core.cards.CardFloat
import dev.usetroupe.android.core.cards.CardForm
import dev.usetroupe.android.core.cards.CardPage
import dev.usetroupe.android.core.cards.CardRun
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.CardView
import dev.usetroupe.android.core.cards.words

/** What a chat's cards read and ask of the app. Links and copies go through the reply's own `MarkdownActions`. */
@Immutable
class CardHooks(
    val store: CardStore,
    /** The chat, in the key of each of its cards. */
    val chat: String,
    /** Sends a message as the reader. */
    val onSend: (String) -> Unit = {},
    /** Whether [onReads] and [onCall] are answered. Until then a card that needs a tool says that it cannot have it. */
    val tools: Boolean = false,
    /** The reads a whole card needs, each time its page opens. The answer goes to the card's view. */
    val onReads: (card: String, reads: List<CardCall>) -> Unit = { _, _ -> },
    /** A tool a press calls. */
    val onCall: (CardAsk.Call) -> Unit = {},
)

/** The cards of the replies drawn here. Null while the setting is off, and outside a chat: an `openui` fence is code. */
val LocalCardHooks = staticCompositionLocalOf<CardHooks?> { null }

/** Draws one component in its [CardScope]. */
internal typealias CardDrawing = @Composable CardScope.(element: CardElement) -> Unit

/** What every component of one card shares. */
@Immutable
internal class CardFace(
    val page: CardPage,
    val streaming: Boolean,
    /** Whether the card's one filled button may be filled. With several, none stands out. */
    val fills: Boolean,
    /** What the reader did as of now, a moment ahead of the page. */
    val now: () -> CardView,
    val edit: (CardEdit) -> Unit,
    val press: (CardRun, CardForm?) -> Unit,
)

/**
 * What a component draws with. Each page makes new ones, so a drawing reads from it and keeps
 * nothing of it in a `remember`.
 *
 * - [page]: the program worked out. Read a prop that can be bound to a `$name` through it.
 * - [view]: what the reader did in the card, as [page] shows it.
 * - [place]: the component's path in the card (`0.2.1`). It names what the component keeps when it
 *   was not written as a statement of its own: `page.widget(element, place)`.
 * - [streaming]: the reply still arrives. Controls work; what sends a message or copies waits.
 * - [form]: the form around the component, or null.
 *
 * What a component does goes through [edit], which changes this card alone, and [press], which runs
 * a button's steps and passes on what they ask of the app.
 */
@Immutable
internal class CardScope(val face: CardFace, val place: String, val form: CardFormFields? = null) {
    val page: CardPage get() = face.page
    val view: CardView get() = page.view
    val streaming: Boolean get() = face.streaming

    /** Draws [value], a child of this component: a component, or bare text. [step] is its place in this one. */
    @Composable
    fun Draw(value: CardValue?, step: Any, form: CardFormFields? = this.form) {
        if (value is CardElement) {
            CardScope(face, "$place.$step", form).Element(value)
        } else {
            val words = value?.words().orEmpty()
            if (words.isNotEmpty()) CardWords(words)
        }
    }

    /** Draws [element] at this scope's own [place]. */
    @Composable
    fun Element(element: CardElement) {
        val drawing = cardDrawings(page.list)[element.name]
        when {
            drawing != null -> drawing(element)
            element.children.any(::draws) -> Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                element.children.forEachIndexed { n, child -> Draw(child, n) }
            }
            else -> CannotDraw(element.name)
        }
    }

    /** Whether anything of [value] can be drawn: a component of the list, or words, at any depth. */
    private fun draws(value: CardValue): Boolean =
        value !is CardElement || value.name in cardDrawings(page.list) || value.children.any(::draws)

    /** The control [element] draws here, and its value to the [form] around it. [entered] has that value at once. */
    @Composable
    fun field(element: CardElement, prop: String = "value"): CardField {
        val field = page.field(element, prop, place, form?.name)
        if (form != null) {
            SideEffect { form[place] = field }
            DisposableEffect(form, place) { onDispose { form[place] = null } }
        }
        return field
    }

    /** What [field] holds now. The page has it a moment later, and a control must not wait for that. */
    fun entered(field: CardField): CardValue = face.now().entered(field.slot) ?: field.value

    fun enter(field: CardField, value: CardValue) = edit(CardEdit.Write(field.slot, value))

    fun edit(edit: CardEdit) = face.edit(edit)

    /** Whether this component's own sheet is open: [float] opens and closes it. */
    fun floats(): Boolean = face.now().float?.widget == place

    fun float(open: Boolean) = edit(CardEdit.Float(if (open) CardFloat(place, page.program) else null))

    /** Runs a button's steps. The fields of the [form] around it go with a message it sends. */
    fun press(run: CardRun) = face.press(run, form?.read())
}

/** The fields of one form that are on screen, for its buttons. The fields are plain memory: only a press reads them. */
internal class CardFormFields(val name: String) {
    private val fields = HashMap<String, CardField>()

    /** The buttons that would send it filled, by place. With exactly one, the keyboard's Send presses it. */
    val sending = mutableStateMapOf<String, CardRun>()

    operator fun set(place: String, field: CardField?) {
        if (field == null) fields.remove(place) else fields[place] = field
    }

    /** What the form holds, its fields in the order they are drawn. */
    fun read(): CardForm = CardForm(name, fields.entries.sortedWith { a, b -> comparePlaces(a.key, b.key) }.map { it.value })
}

/** `0.2` comes before `0.10`. */
internal fun comparePlaces(a: String, b: String): Int {
    val (left, right) = a.split('.') to b.split('.')
    for (n in 0 until minOf(left.size, right.size)) {
        val (x, y) = left[n].toIntOrNull() to right[n].toIntOrNull()
        val order = if (x != null && y != null) x.compareTo(y) else left[n].compareTo(right[n])
        if (order != 0) return order
    }
    return left.size - right.size
}
