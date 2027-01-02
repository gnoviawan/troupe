package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.error
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.cards.CardEdit
import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardField
import dev.usetroupe.android.core.cards.CardSlot
import dev.usetroupe.android.core.cards.CardText
import dev.usetroupe.android.core.cards.CardTyped
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.words
import dev.usetroupe.android.core.design.INTER_NUMERIC_FEATURES
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.troupeShadow
import dev.usetroupe.android.feature.chat.transcript.media.PlayGlyph
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlin.math.roundToLong

/** Text fields, sliders and timers of the tool list. */
internal val ToolFields: Map<String, CardDrawing> = drawings {
    draw("Input") { TextInput(it, field(it), lines = 1) }
    draw("TextArea") { TextInput(it, field(it), lines = (it.number("rows") ?: 3.0).coerceIn(2.0, 20.0).toInt()) }
    draw("Slider") { SliderInput(it) }
    draw("Timer") { Timer(it) }
}

/** A control under its label, over what is wrong with it. */
@Composable
internal fun Labelled(label: String, problem: String?, control: @Composable () -> Unit) {
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        if (label.isNotEmpty()) CardWords(label, TroupeTheme.typography.button)
        control()
        if (problem != null) {
            CardWords(
                problem,
                TroupeTheme.typography.caption,
                TroupeTheme.colors.destructive.readableOn(cardInk().ground),
                Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            )
        }
    }
}

/** A text field for [field], whose `type` can be `number` or `password`. */
@Composable
internal fun CardScope.TextInput(element: CardElement, field: CardField, lines: Int) {
    val type = element.text("type")
    val typed = if (type == "number") CardTyped.Number else CardTyped.Text
    val submit = form?.sending?.values?.singleOrNull()
    val focus = LocalFocusManager.current
    Labelled(field.label, field.problem) {
        CardTextField(
            words = face.now().words(field.slot, entered(field)),
            onWords = { edit(CardEdit.Type(field.slot, it, typed)) },
            label = field.label,
            hint = element.text("placeholder"),
            problem = field.problem,
            lines = lines,
            secret = type == "password",
            keyboard = KeyboardOptions(
                capitalization = if (typed == CardTyped.Text && type != "password") KeyboardCapitalization.Sentences else KeyboardCapitalization.None,
                keyboardType = when (type) {
                    "number" -> KeyboardType.Decimal
                    "password" -> KeyboardType.Password
                    "email" -> KeyboardType.Email
                    "url" -> KeyboardType.Uri
                    else -> KeyboardType.Text
                },
                imeAction = if (lines > 1) ImeAction.Default else if (submit != null) ImeAction.Send else ImeAction.Done,
            ),
            onSubmit = {
                focus.clearFocus()
                submit?.let(::press)
            },
        )
    }
}

/** The app's text field: a 44 dp box with a field border that takes the focus colour. */
@Composable
private fun CardTextField(
    words: String,
    onWords: (String) -> Unit,
    label: String,
    hint: String,
    problem: String?,
    lines: Int,
    secret: Boolean,
    keyboard: KeyboardOptions,
    onSubmit: () -> Unit,
) {
    val colors = TroupeTheme.colors
    val style = TroupeTheme.typography.field
    val interaction = remember { MutableInteractionSource() }
    val focused by interaction.collectIsFocusedAsState()
    BasicTextField(
        value = words,
        onValueChange = onWords,
        singleLine = lines == 1,
        minLines = lines,
        maxLines = if (lines == 1) 1 else maxOf(lines, 8),
        textStyle = style.copy(color = colors.foreground),
        cursorBrush = SolidColor(colors.foreground),
        visualTransformation = if (secret) PasswordVisualTransformation() else VisualTransformation.None,
        keyboardOptions = keyboard,
        keyboardActions = KeyboardActions(onDone = { onSubmit() }, onSend = { onSubmit() }),
        interactionSource = interaction,
        modifier = Modifier.fillMaxWidth().cardTyping().semantics {
            contentDescription = label.ifEmpty { hint }
            if (problem != null) error(problem)
        },
        decorationBox = { inner ->
            FieldBox(focused, wrong = problem != null) {
                if (words.isEmpty()) Text(hint, style = style, color = colors.mutedForeground, modifier = Modifier.clearAndSetSemantics {})
                inner()
            }
        },
    )
}

/** The edge and the fill of whatever the reader enters something in. */
@Composable
internal fun FieldBox(focused: Boolean, wrong: Boolean, modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    val colors = TroupeTheme.colors
    val edge = when {
        wrong -> colors.destructive
        focused -> colors.focusRing
        else -> colors.fieldBorder
    }
    Box(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .clip(TroupeRadii.LgShape)
            .background(colors.background)
            .border(TroupeHairline.Regular, edge, TroupeRadii.LgShape)
            .then(modifier)
            .padding(horizontal = 12.dp, vertical = 12.dp),
        contentAlignment = Alignment.TopStart,
    ) { content() }
}

/** The ends of a slider and its step. */
internal data class SliderRange(val min: Double, val max: Double, val step: Double) {
    /** The value on the step nearest to [at], a place on the track from 0 to 1. */
    fun value(at: Float): Double {
        val steps = (at * (max - min) / step).roundToLong()
        return CardText.clean(min + steps * step).coerceIn(min, max)
    }

    fun place(value: Double): Float = ((value - min) / (max - min)).toFloat().coerceIn(0f, 1f)

    /** The stops between the ends, when they are few enough for a screen reader to step through. */
    val stops: Int
        get() {
            val count = (max - min) / step
            val whole = count.roundToInt()
            return if (count in 2.0..100.0 && abs(count - whole) < 1e-6) whole - 1 else 0
        }

    companion object {
        fun of(element: CardElement): SliderRange {
            val min = element.number("min") ?: 0.0
            val max = element.number("max")?.takeIf { it > min } ?: (min + 100)
            return SliderRange(min, max, element.number("step")?.takeIf { it > 0 } ?: 1.0)
        }
    }
}

/** `12 min`, `$12`: a currency sign goes before the number, any other unit after it. */
internal fun withUnit(value: Double, unit: String): String {
    val shown = CardText.format(value).orEmpty()
    return if (unit.firstOrNull() in "$€£¥₹".toList()) "$unit$shown" else "$shown$unit"
}

/** `Slider`: its label and value, over the track, over the words of its marks. */
@Composable
private fun CardScope.SliderInput(element: CardElement) {
    val field = field(element)
    val range = SliderRange.of(element)
    val value = ((entered(field) as? CardValue.Num)?.value?.takeIf(Double::isFinite) ?: range.min).coerceIn(range.min, range.max)
    val marks = element.items("marks").mapNotNull { mark ->
        val fields = mark as? CardValue.Fields ?: return@mapNotNull null
        val at = (fields["value"] as? CardValue.Num)?.value?.takeIf { it in range.min..range.max } ?: return@mapNotNull null
        range.place(at) to fields["label"]?.words().orEmpty()
    }.sortedBy { it.first }
    Column(Modifier.fillMaxWidth()) {
        CardTrack(field.label, value, range, element.text("unit")) { enter(field, CardValue.Num(it)) }
        if (marks.isNotEmpty()) Marks(marks)
        field.problem?.let { CardWords(it, TroupeTheme.typography.caption, TroupeTheme.colors.destructive.readableOn(cardInk().ground)) }
    }
}

/** A label with the value beside it, over the track that changes it. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun CardTrack(label: String, value: Double, range: SliderRange, unit: String, onValue: (Double) -> Unit) {
    val colors = TroupeTheme.colors
    val shown = withUnit(value, unit)
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        CardWords(label, modifier = Modifier.weight(1f).clearAndSetSemantics {})
        CardWords(
            shown,
            TroupeTheme.typography.button.copy(fontFeatureSettings = INTER_NUMERIC_FEATURES),
            modifier = Modifier.clearAndSetSemantics {},
        )
    }
    val state = remember(range.stops) { SliderState(range.place(value), range.stops) }
    state.value = range.place(value)
    Slider(
        state = state,
        onValueChange = { range.value(it).let { next -> if (next != value) onValue(next) } },
        modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp).semantics {
            contentDescription = label.ifEmpty { "Value" }
            stateDescription = shown
        },
        thumb = { Box(Modifier.size(22.dp).troupeShadow(TroupeTheme.shadows.control, TroupeRadii.Full, fill = colors.foreground)) },
        track = {
            Box(Modifier.fillMaxWidth().height(6.dp).clip(TroupeRadii.Full).background(colors.foreground.copy(alpha = 0.12f))) {
                Box(Modifier.fillMaxWidth(it.coercedValueAsFraction).height(6.dp).background(colors.foreground.copy(alpha = 0.6f)))
            }
        },
    )
}

/** The words under a slider's track, each centred on its place there, with the ends kept inside. */
@Composable
private fun Marks(marks: List<Pair<Float, String>>) {
    val quiet = cardInk().quiet
    Layout(
        content = { marks.forEach { CardWords(it.second, TroupeTheme.typography.caption, quiet) } },
        modifier = Modifier.fillMaxWidth().clearAndSetSemantics {},
    ) { words, constraints ->
        val room = constraints.maxWidth.takeIf { constraints.hasBoundedWidth } ?: 0
        // Each word has the track from halfway to the one before to halfway to the next.
        fun edge(n: Int): Float = if (n == 0) 0f else if (n == marks.size) 1f else (marks[n - 1].first + marks[n].first) / 2
        val placed = words.mapIndexed { n, word ->
            word.measure(Constraints(maxWidth = ((edge(n + 1) - edge(n)) * room).roundToInt().coerceAtLeast(0)))
        }
        layout(room, placed.maxOfOrNull { it.height } ?: 0) {
            placed.forEachIndexed { n, word ->
                val (from, to) = (edge(n) * room).roundToInt() to (edge(n + 1) * room).roundToInt()
                val at = (marks[n].first * room).roundToInt() - word.width / 2
                word.placeRelative(at.coerceIn(from, maxOf(from, to - word.width)), 0)
            }
        }
    }
}

/** `90` as `1:30`, and `3700` as `1:01:40`. */
internal fun clockText(seconds: Double): String {
    val all = seconds.coerceAtLeast(0.0).roundToLong()
    fun two(n: Long) = n.toString().padStart(2, '0')
    return if (all >= 3600) "${all / 3600}:${two(all / 60 % 60)}:${two(all % 60)}" else "${all / 60}:${two(all % 60)}"
}

/** `Timer`: counts the seconds in its `$name` down to nothing. */
@Composable
private fun CardScope.Timer(element: CardElement) {
    val field = field(element, "seconds")
    val left = (entered(field) as? CardValue.Num)?.value?.takeIf(Double::isFinite)?.coerceAtLeast(0.0) ?: 0.0
    val full = when (val slot = field.slot) {
        is CardSlot.State -> page.default(slot.name)
        is CardSlot.Own -> element["seconds"]
    }.let { (it as? CardValue.Num)?.value } ?: left
    val runs = face.now().counts(field.slot)
    Column(Modifier.fillMaxWidth()) {
        if (field.label.isNotEmpty()) CardWords(field.label, TroupeTheme.typography.caption, cardInk().quiet)
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            CardWords(clockText(left), titleStyle("2xl"), modifier = Modifier.weight(1f))
            RoundAction(if (runs) "Pause" else "Start", enabled = left > 0, onClick = { edit(CardEdit.Count(field.slot, if (runs) null else left)) }) { tint ->
                if (runs) GlyphIcon(TroupeIcons.Pause, tint) else PlayGlyph(16.dp, tint)
            }
            RoundAction(
                "Reset",
                enabled = left != full,
                onClick = {
                    edit(CardEdit.Count(field.slot, null))
                    enter(field, CardValue.Num(full))
                },
            ) { tint -> GlyphIcon(TroupeIcons.RotateCcw, tint) }
        }
    }
}

@Composable
private fun GlyphIcon(icon: ImageVector, tint: Color) {
    Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(18.dp))
}

/** A round 48 dp button with an edge, for a control's own actions. */
@Composable
internal fun RoundAction(label: String, enabled: Boolean, onClick: () -> Unit, glyph: @Composable (tint: Color) -> Unit) {
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val ink = cardInk().fore
    Box(
        Modifier
            .size(48.dp)
            .alpha(if (enabled) 1f else 0.5f)
            .background(if (pressed) ink.copy(alpha = 0.10f) else Color.Transparent, TroupeRadii.Full)
            .border(TroupeHairline.Regular, TroupeTheme.colors.border, TroupeRadii.Full)
            .clickable(interaction, indication = null, enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) { glyph(ink) }
}
