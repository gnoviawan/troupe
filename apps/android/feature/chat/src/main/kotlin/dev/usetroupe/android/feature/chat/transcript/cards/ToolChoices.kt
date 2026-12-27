package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardField
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.words
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme

/** What the reader picks from or ticks in the tool list. A pick is a neutral fill, never a colour. */
internal val ToolChoices: Map<String, CardDrawing> = drawings {
    draw("Select") { Select(it, field(it), choices(it, "options")) }
    draw("DatePicker") { DateInput(it, field(it)) }
    draw("Checkbox") { Tick(it) }
    draw("RadioGroup") { Radios(field(it), it.text("variant"), choices(it, "options")) }
    draw("SegmentedControl") { Segments(field(it), choices(it, "options"), across = it.on("block")) }
}

/** One choice of a list. */
internal data class Choice(val value: String, val label: String, val description: String = "")

/** The choices in a list prop: bare words, or a value with its label. */
internal fun choices(element: CardElement, prop: String): List<Choice> {
    fun read(field: (String) -> CardValue?): Choice {
        val (value, label) = field("value")?.words().orEmpty() to field("label")?.words().orEmpty()
        return Choice(value.ifEmpty { label }, label.ifEmpty { value }, field("description")?.words().orEmpty())
    }
    fun open(value: CardValue): List<Choice> = when (value) {
        is CardValue.Items -> value.items.flatMap(::open)
        is CardValue.Fields -> listOf(read(value::get))
        is CardElement -> listOf(read(value::get))
        CardValue.Null -> emptyList()
        else -> value.words().let { listOf(Choice(it, it)) }
    }
    return element.items(prop).flatMap(::open)
}

/** `Select`: the pick in a field, which opens the list in a bottom sheet. */
@Composable
internal fun CardScope.Select(element: CardElement, field: CardField, options: List<Choice>) {
    val colors = TroupeTheme.colors
    val held = entered(field).words()
    val picked = options.firstOrNull { it.value == held && held.isNotEmpty() }
    val hint = element.text("placeholder").ifEmpty { "Select" }
    Labelled(field.label, field.problem) {
        OpenerField(
            words = picked?.label,
            hint = hint,
            label = field.label,
            wrong = field.problem != null,
            onOpen = { float(true) },
        ) { Icon(TroupeIcons.ChevronDown, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp)) }
    }
    CardSheet(open = floats(), title = field.label.ifEmpty { hint }, onClose = { float(false) }) {
        Column(Modifier.fillMaxWidth().selectableGroup()) {
            options.forEach { option ->
                ChoiceRow(option, picked = option.value == held) {
                    enter(field, CardValue.Text(option.value))
                    float(false)
                }
            }
        }
    }
}

/** A field that opens a sheet to pick in, with [words] picked or [hint] in it. */
@Composable
internal fun OpenerField(words: String?, hint: String, label: String, wrong: Boolean, onOpen: () -> Unit, glyph: @Composable () -> Unit) {
    val colors = TroupeTheme.colors
    val press = Modifier
        .clickable(interactionSource = null, indication = null, role = Role.DropdownList, onClick = onOpen)
        .semantics { if (label.isNotEmpty()) contentDescription = "$label, ${words ?: hint}" }
    FieldBox(focused = false, wrong = wrong, modifier = press) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            CardWords(
                words ?: hint,
                TroupeTheme.typography.field,
                if (words == null) colors.mutedForeground else colors.foreground,
                Modifier.weight(1f),
            )
            glyph()
        }
    }
}

/** One choice in a sheet. Its words wrap; the picked one fills. */
@Composable
private fun ChoiceRow(option: Choice, picked: Boolean, onPick: () -> Unit) {
    val colors = TroupeTheme.colors
    Column(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .clip(TroupeRadii.LgShape)
            .background(colors.foreground.copy(alpha = if (picked) 0.10f else 0f))
            .selectable(selected = picked, role = Role.RadioButton, onClick = onPick)
            .padding(horizontal = 14.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.Center,
    ) {
        CardWords(option.label)
        if (option.description.isNotEmpty()) CardWords(option.description, TroupeTheme.typography.caption, colors.mutedForeground)
    }
}

/** A tick box as the app's questions have it: neutral, filled with the text colour. */
@Composable
private fun TickBox(ticked: Boolean) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(5.dp)
    Box(
        Modifier
            .size(18.dp)
            .background(if (ticked) colors.foreground else Color.Transparent, shape)
            .border(1.5.dp, if (ticked) colors.foreground else colors.fieldBorder, shape),
        contentAlignment = Alignment.Center,
    ) {
        if (ticked) Icon(TroupeIcons.Check, contentDescription = null, tint = colors.background, modifier = Modifier.size(12.dp))
    }
}

@Composable
private fun RadioDot(picked: Boolean) {
    val colors = TroupeTheme.colors
    Box(
        Modifier.size(18.dp).border(if (picked) 5.dp else 1.5.dp, if (picked) colors.foreground else colors.fieldBorder, TroupeRadii.Full),
    )
}

/** A mark with its words, all one press: the row is the control, so [press] says which it is. */
@Composable
private fun MarkedRow(press: Modifier, label: String, description: String, struck: Boolean, mark: @Composable () -> Unit) {
    val ink = cardInk()
    val body = TroupeTheme.typography.body
    Row(
        press.heightIn(min = 48.dp).padding(vertical = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Box(Modifier.height(lineHeight()), contentAlignment = Alignment.Center) { mark() }
        Column(Modifier.weight(1f)) {
            CardWords(label, if (struck) body.copy(textDecoration = TextDecoration.LineThrough) else body, if (struck) ink.quiet else ink.fore)
            if (description.isNotEmpty()) CardWords(description, TroupeTheme.typography.caption, ink.quiet)
        }
    }
}

@Composable
private fun CardScope.Tick(element: CardElement) {
    val field = field(element, "checked")
    val ticked = entered(field) == CardValue.Bool(true)
    Labelled("", field.problem) {
        MarkedRow(
            press = Modifier.fillMaxWidth().toggleable(ticked, interactionSource = null, indication = null, role = Role.Checkbox) {
                enter(field, CardValue.Bool(it))
            },
            label = field.label,
            description = "",
            struck = ticked && element.on("lineThrough"),
        ) { TickBox(ticked) }
    }
}

@Composable
internal fun CardScope.Radios(field: CardField, look: String, options: List<Choice>) {
    val held = entered(field).words()
    val pick = { option: Choice -> enter(field, CardValue.Text(option.value)) }
    val group = Modifier.fillMaxWidth().selectableGroup()
    Labelled(field.label, field.problem) {
        when (look) {
            "pills" -> FlowRow(group, horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                options.forEach { Pill(it.label, picked = it.value == held) { pick(it) } }
            }
            "cards" -> CardCells(options.size, columns = 2, least = 200.dp, gap = 8.dp, knowSizes = true, modifier = group) { n ->
                val option = options[n]
                val picked = option.value == held
                val colors = TroupeTheme.colors
                val edge = if (picked) colors.foreground.copy(alpha = 0.12f) else colors.border
                Box(
                    Modifier
                        .clip(RoundedCornerShape(10.dp))
                        .background(colors.foreground.copy(alpha = if (picked) 0.05f else 0f))
                        .border(TroupeHairline.Regular, edge, RoundedCornerShape(10.dp))
                        .selectable(picked, interactionSource = null, indication = null, role = Role.RadioButton) { pick(option) }
                        .padding(horizontal = 12.dp),
                ) { MarkedRow(Modifier.fillMaxWidth(), option.label, option.description, struck = false) { RadioDot(picked) } }
            }
            else -> Column(group) {
                options.forEach { option ->
                    val picked = option.value == held
                    val press = Modifier.fillMaxWidth().selectable(picked, interactionSource = null, indication = null, role = Role.RadioButton) { pick(option) }
                    MarkedRow(press, option.label, option.description, struck = false) { RadioDot(picked) }
                }
            }
        }
    }
}

@Composable
private fun Pill(label: String, picked: Boolean, onPick: () -> Unit) {
    val colors = TroupeTheme.colors
    Box(
        Modifier
            .heightIn(min = 44.dp)
            .clip(RoundedCornerShape(22.dp))
            .background(colors.foreground.copy(alpha = if (picked) 0.10f else 0f))
            .border(TroupeHairline.Regular, colors.border, RoundedCornerShape(22.dp))
            .selectable(picked, interactionSource = null, indication = null, role = Role.RadioButton, onClick = onPick)
            .padding(horizontal = 14.dp, vertical = 8.dp),
        contentAlignment = Alignment.Center,
    ) { CardWords(label) }
}

/** `SegmentedControl`: one track of short choices. Those that do not fit go on a second line. */
@Composable
private fun CardScope.Segments(field: CardField, options: List<Choice>, across: Boolean) {
    val colors = TroupeTheme.colors
    val held = entered(field).words()
    val share = if (across) FlexChild(grow = 1f, shrinks = true, basis = CardLength.Fixed(0.dp)) else FlexChild(shrinks = true)
    CardFlex(
        flex = remember(options.size, across) { List(options.size) { share } },
        gap = 2.dp,
        justify = Across.Start,
        align = Beside.Stretch,
        wraps = false,
        modifier = (if (across) Modifier.fillMaxWidth() else Modifier)
            .clip(TroupeRadii.XlShape)
            .background(colors.muted)
            .padding(4.dp)
            .selectableGroup(),
    ) { n ->
        val option = options[n]
        val picked = option.value == held
        Box(
            Modifier
                .heightIn(min = 44.dp)
                .clip(RoundedCornerShape(9.dp))
                .background(colors.foreground.copy(alpha = if (picked) 0.10f else 0f))
                .selectable(picked, interactionSource = null, indication = null, role = Role.RadioButton) { enter(field, CardValue.Text(option.value)) }
                .padding(horizontal = 12.dp, vertical = 8.dp),
            contentAlignment = Alignment.Center,
        ) {
            CardWords(
                option.label,
                TroupeTheme.typography.button.copy(textAlign = TextAlign.Center),
                if (picked) colors.foreground else colors.mutedForeground,
            )
        }
    }
}
