package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardField
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.words
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.composer.IosSwitch

/**
 * Forms and buttons of the standard list, on the tool list's controls. A value is what that list
 * keeps: a slider's is a list, boxes are by name.
 */
internal val ReportFields: Map<String, CardDrawing> = drawings {
    draw("Form") { Form(it) }
    draw("FormControl") { Control(it) }
    draw("Input") { TextInput(it, field(it), lines = 1) }
    draw("TextArea") { TextInput(it, field(it), lines = (it.number("rows") ?: 3.0).coerceIn(2.0, 20.0).toInt()) }
    draw("Select") { Select(it, field(it), choices(it, "items")) }
    draw("RadioGroup") { Radios(field(it), "", choices(it, "items")) }
    draw("DatePicker") { if (it.text("mode") == "range") Days(it) else DateInput(it, field(it)) }
    draw("Slider") { Numbers(it) }
    draw("CheckBoxGroup") { Ticks(it, switches = false) }
    draw("SwitchGroup") { Ticks(it, switches = true) }
    draw("Chips") { Options(it, cards = false) }
    draw("OptionCards") { Options(it, cards = true) }
    // In a box of its own, so a row does not make it taller.
    draw("Button") { Box { ReportButton(it) } }
    draw("Buttons") { ButtonLine(it) }
    draw("IconButton") { Box { ReportIconButton(it) } }
}

/** `Form`: its fields, then the buttons that send them. */
@Composable
private fun CardScope.Form(element: CardElement) {
    val name = page.widget(element, place)
    val form = remember(name) { CardFormFields(name) }
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(16.dp)) {
        opened(element.items("fields")).forEachIndexed { n, field -> key(n) { Draw(field, n, form) } }
        when (val buttons = element["buttons"]) {
            is CardValue.Items -> CardScope(face, "$place.b", form).ButtonRow(opened(buttons.items))
            else -> Draw(buttons, "b", form)
        }
    }
}

/** `FormControl`: a field under its label, over a hint. */
@Composable
private fun CardScope.Control(element: CardElement) {
    val input = element.inner("input") ?: return
    val named = remember(element) {
        if (input.text("label").isEmpty()) input.recast(input.name, "label" to CardValue.Text(element.text("label"))) else input
    }
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Draw(named, "i")
        if (element.text("hint").isNotEmpty()) CardWords(element.text("hint"), TroupeTheme.typography.caption, cardInk().quiet)
    }
}

/** What a group is called when nothing around it says so. */
private fun CardElement.called(field: CardField): String = field.label.ifEmpty { text("name") }

/** A `DatePicker` of two days, `{from, to}`. */
@Composable
private fun CardScope.Days(element: CardElement) {
    val field = field(element)
    val held = entered(field) as? CardValue.Fields ?: CardValue.Fields(emptyMap())
    fun day(end: String) = dayOf(held.text(end))
    Labelled(field.label, field.problem) {
        CardCells(2, columns = 2, least = 140.dp, gap = 8.dp, knowSizes = true, modifier = Modifier.fillMaxWidth()) { n ->
            val end = if (n == 0) "from" else "to"
            val scope = at(end)
            DayField(
                held = day(end),
                label = if (n == 0) "From" else "To",
                hint = "Pick a date",
                problem = null,
                first = if (n == 0) null else day("from"),
                last = if (n == 0) day("to") else null,
                open = scope.floats(),
                onOpen = scope::float,
            ) { enter(field, CardValue.Fields(held.fields + (end to CardValue.Text(it.toString())))) }
        }
    }
}

/** [held] with one end moved to [at]. It pushes the other end along. */
internal fun movedEnd(held: List<Double>, end: Int, at: Double): List<Double> = held.mapIndexed { n, value ->
    when {
        n == end -> at
        end == 0 -> maxOf(value, at)
        else -> minOf(value, at)
    }
}

/** `Slider`, whose value is a list: one number, or the two ends of a range. */
@Composable
private fun CardScope.Numbers(element: CardElement) {
    val field = field(element)
    val range = remember(element) {
        val given = SliderRange.of(element)
        val whole = if (element.text("variant") == "discrete") 1.0 else (given.max - given.min) / 100
        given.copy(step = element.number("step")?.takeIf { it > 0 } ?: whole)
    }
    val value = entered(field)
    val held = (if (value is CardValue.Items) value.items else listOf(value))
        .mapNotNull { (it as? CardValue.Num)?.value?.takeIf(Double::isFinite) }
        .take(2)
        .ifEmpty { listOf(range.min) }
        .map { it.coerceIn(range.min, range.max) }
    val label = element.called(field)
    Labelled("", field.problem) {
        Column(Modifier.fillMaxWidth()) {
            held.forEachIndexed { n, now ->
                val name = if (held.size == 1) label else if (n == 0) "$label, from" else "$label, to"
                CardTrack(name, now, range, unit = "") { at -> enter(field, CardValue.Items(movedEnd(held, n, at).map(CardValue::Num))) }
            }
        }
    }
}

/** `CheckBoxGroup` and `SwitchGroup`: a map of each item's name to whether it is on. */
@Composable
private fun CardScope.Ticks(element: CardElement, switches: Boolean) {
    val items = element.elements("items", if (switches) "SwitchItem" else "CheckBoxItem")
    val defaults = items.associate { it.text("name") to CardValue.Bool(it.on("defaultChecked")) }
    val field = field(remember(element) { element.recast(element.name, "defaultValue" to CardValue.Fields(defaults)) })
    val held = defaults + (entered(field) as? CardValue.Fields)?.fields.orEmpty()
    Labelled(field.label, field.problem) {
        Framed(element.text("variant").ifEmpty { "clear" }, 12.dp, Modifier.fillMaxWidth()) {
            Column(Modifier.fillMaxWidth().semantics { contentDescription = element.called(field) }) {
                items.forEach { item ->
                    val name = item.text("name")
                    val on = held[name] == CardValue.Bool(true)
                    val press = Modifier.fillMaxWidth().toggleable(
                        value = on,
                        interactionSource = null,
                        indication = null,
                        role = if (switches) Role.Switch else Role.Checkbox,
                    ) { enter(field, CardValue.Fields(held + (name to CardValue.Bool(it)))) }
                    MarkedRow(press, item.text("label").ifEmpty { name }, item.text("description"), struck = false) {
                        if (switches) IosSwitch(on) else TickBox(on)
                    }
                }
            }
        }
    }
}

/** What is held after a press on [value]: one of several, or with [many] any of them. */
internal fun toggled(held: List<String>, value: String, many: Boolean): CardValue {
    val on = value in held
    if (many) return CardValue.Items((if (on) held - value else held + value).map(CardValue::Text))
    return if (on) CardValue.Null else CardValue.Text(value)
}

/** `Chips` and `OptionCards`: one of several, or any of them. */
@Composable
private fun CardScope.Options(element: CardElement, cards: Boolean) {
    val many = element.text("type") == "multiple"
    val field = field(element)
    val value = entered(field)
    val held = (if (value is CardValue.Items) value.items else listOf(value)).map { it.words() }.filter(String::isNotEmpty)
    val items = opened(element.items("items")).filterIsInstance<CardElement>().filter { it.text("value").isNotEmpty() }
    val group = Modifier.fillMaxWidth().then(if (many) Modifier else Modifier.selectableGroup()).semantics { contentDescription = element.called(field) }

    fun press(item: CardElement): Modifier {
        val name = item.text("value")
        val able = !item.on("disabled")
        val onPress = { enter(field, toggled(held, name, many)) }
        return if (many) {
            Modifier.toggleable(name in held, interactionSource = null, indication = null, enabled = able, role = Role.Checkbox) { onPress() }
        } else {
            Modifier.selectable(name in held, interactionSource = null, indication = null, enabled = able, role = Role.RadioButton, onClick = onPress)
        }
    }
    Labelled(field.label, field.problem) {
        if (cards) {
            CardCells(items.size, columns = 2, least = 140.dp, gap = 8.dp, knowSizes = true, modifier = group) { n ->
                OptionCard(items[n], picked = items[n].text("value") in held, press(items[n]))
            }
        } else {
            FlowRow(group, horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                items.forEach { Chip(it, picked = it.text("value") in held, press(it)) }
            }
        }
    }
}

@Composable
private fun Chip(item: CardElement, picked: Boolean, press: Modifier) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(24.dp)
    Row(
        Modifier
            .heightIn(min = 48.dp)
            .alpha(if (item.on("disabled")) 0.5f else 1f)
            .clip(shape)
            .background(colors.foreground.copy(alpha = if (picked) 0.10f else 0f))
            .border(TroupeHairline.Regular, colors.border, shape)
            .then(press)
            .padding(horizontal = 14.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        item.inner("icon")?.let { Icon(iconOf(it), contentDescription = null, tint = cardInk().quiet, modifier = Modifier.size(16.dp)) }
        CardWords(item.text("label").ifEmpty { item.text("value") }, modifier = Modifier.weight(1f, fill = false))
    }
}

@Composable
private fun OptionCard(item: CardElement, picked: Boolean, press: Modifier) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(10.dp)
    Column(
        Modifier
            .heightIn(min = 48.dp)
            .alpha(if (item.on("disabled")) 0.5f else 1f)
            .clip(shape)
            .background(colors.foreground.copy(alpha = if (picked) 0.05f else 0f))
            .border(TroupeHairline.Regular, if (picked) colors.foreground.copy(alpha = 0.12f) else colors.border, shape)
            .then(press)
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        item.inner("topContent")?.let { top ->
            if (top.name == "Icon") {
                Icon(iconOf(top), contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(20.dp))
            } else {
                Picture(top.text("src"), top.text("alt"), ratio = 16.0 / 9, radius = 8.dp, whole = false)
            }
        }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            CardWords(item.text("title").ifEmpty { item.text("value") }, modifier = Modifier.weight(1f))
            // The tick's place is kept, so a pick moves no words.
            Box(Modifier.padding(top = 4.dp).size(16.dp)) {
                if (picked) Icon(TroupeIcons.Check, contentDescription = null, tint = cardInk().fore, modifier = Modifier.size(16.dp))
            }
        }
        if (item.text("subtitle").isNotEmpty()) CardWords(item.text("subtitle"), TroupeTheme.typography.caption, cardInk().quiet)
    }
}

/** `Button`, on the tool list's own. Only a primary one checks its form. */
@Composable
private fun CardScope.ReportButton(element: CardElement) {
    val solid = element.asksToFill()
    val look = if (solid) "solid" else if (element.text("variant") == "tertiary") "ghost" else "soft"
    val color = if (element.text("type") == "destructive") "danger" else ""
    val asTool = remember(element) {
        element.recast("Button", "variant" to CardValue.Text(look), "color" to CardValue.Text(color), "checks" to CardValue.Bool(solid))
    }
    ToolButtons.getValue("Button")(asTool)
}

@Composable
private fun CardScope.ReportIconButton(element: CardElement) {
    val look = when (element.text("variant")) {
        "primary" -> "solid"
        "tertiary" -> "ghost"
        else -> "outline"
    }
    val asTool = remember(element) {
        val icon = element.inner("icon")?.text("name") ?: element.text("icon")
        val label = element.text("name").replace('-', ' ').replace('_', ' ')
        element.recast(
            "IconButton",
            "icon" to CardValue.Text(icon),
            "label" to CardValue.Text(label),
            "variant" to CardValue.Text(look),
            "checks" to CardValue.Bool(look == "solid"),
        )
    }
    ToolButtons.getValue("IconButton")(asTool)
}

/** `Buttons`: on one line that wraps, or with `column` one above the other. */
@Composable
private fun CardScope.ButtonLine(element: CardElement) {
    val buttons = opened(element.items("buttons"))
    if (element.text("direction") == "column") {
        Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            buttons.forEachIndexed { n, button -> key(n) { Draw((button as? CardElement)?.recast(button.name, "block" to CardValue.Bool(true)) ?: button, n) } }
        }
    } else {
        ButtonRow(buttons)
    }
}

@Composable
private fun CardScope.ButtonRow(buttons: List<CardValue>) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        buttons.forEachIndexed { n, button -> key(n) { Draw(button, n) } }
    }
}
