package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme

/** Boxes, lines and columns of the tool list. */
internal val ToolLayout: Map<String, CardDrawing> = drawings {
    draw("Card") { Card(it) }
    draw("Col") { Lines(it, 8.dp) }
    draw("Row") { Line(it) }
    draw("Grid") { Cells(it) }
    draw("Box") { Boxed(it) }
    draw("Form") { Form(it) }
    draw("Carousel") { Carousel(it) }
    draw("Divider") { Box(Modifier.fillMaxWidth().height(TroupeHairline.Regular).background(TroupeTheme.colors.border)) }
    draw("Spacer") { Spacer(Modifier) }
}

@Composable
private fun CardScope.Card(element: CardElement) {
    val colors = TroupeTheme.colors
    if (element.text("variant") == "soft") {
        val fill = colors.muted.copy(alpha = 0.4f)
        WithCardInk(cardInk().on(fill)) {
            Lines(element, 12.dp, Modifier.fillMaxWidth().background(fill, TroupeRadii.LgShape).padding(element.space("padding") ?: 12.dp))
        }
    } else {
        WithCardInk(cardInk().on(colors.card)) {
            Lines(
                element,
                12.dp,
                Modifier
                    .fillMaxWidth()
                    .background(colors.card, TroupeRadii.XlShape)
                    .border(TroupeHairline.Regular, colors.border, TroupeRadii.XlShape)
                    .padding(element.space("padding") ?: 16.dp),
            )
        }
    }
}

/** A child and its place among all of [children], the ones that show nothing left out. */
private fun CardElement.shown(): List<IndexedValue<CardValue>> = children.withIndex().filter { (_, child) ->
    if (child is CardElement) child.name != "Celebration" else child is CardValue.Text && child.value.isNotBlank() || child is CardValue.Num
}

/** The children of [element] one above the other: controls at their own width, the rest across the card. */
@Composable
internal fun CardScope.Lines(
    element: CardElement,
    gap: Dp,
    modifier: Modifier = Modifier,
    form: CardFormFields? = this.form,
    vertical: Arrangement.Vertical = Arrangement.spacedBy(element.space("gap") ?: gap),
) {
    val align = element.text("align")
    Column(
        modifier,
        verticalArrangement = vertical,
        horizontalAlignment = when (align) {
            "center" -> Alignment.CenterHorizontally
            "end" -> Alignment.End
            else -> Alignment.Start
        },
    ) {
        element.shown().forEach { (n, child) ->
            key(n) {
                val across = align == "stretch" || (align.isEmpty() && !hugs(child))
                if (across) {
                    Box(Modifier.fillMaxWidth(), propagateMinConstraints = true) { Draw(child, n, form) }
                } else {
                    Aligned(align) { Draw(child, n, form) }
                }
            }
        }
    }
}

/** `Row`: chips and buttons go on to the next line, words and controls give way first. */
@Composable
private fun CardScope.Line(element: CardElement) {
    val children = element.shown()
    val spreads = element.text("justify") == "between" || children.any { it.value.isA("Spacer") }
    val flows = children.any { it.value.isA("Badge") || it.value.isA("Card") } ||
        children.all { it.value.isA("Button") || it.value.isA("IconButton") || it.value.isA("Link") || it.value.isA("Spacer") }
    Flex(element, children, gap = 8.dp, align = Beside.Center, wraps = element.on("wrap") || (flows && !spreads))
}

private fun CardValue.isA(name: String): Boolean = this is CardElement && this.name == name

@Composable
private fun CardScope.Flex(
    element: CardElement,
    children: List<IndexedValue<CardValue>>,
    gap: Dp,
    align: Beside,
    wraps: Boolean,
    modifier: Modifier = Modifier,
) {
    CardFlex(
        flex = remember(element) { children.map { flexOf(it.value) } },
        gap = element.space("gap") ?: gap,
        justify = across(element.text("justify")),
        align = beside(element.text("align"), align),
        wraps = wraps,
        modifier = modifier,
    ) { n ->
        val (step, child) = children[n]
        if (child.isA("Divider")) {
            Box(Modifier.width(TroupeHairline.Regular).height(20.dp).background(TroupeTheme.colors.border))
        } else {
            Draw(child, step)
        }
    }
}

/** The widest a grid's `minChildWidth` holds a cell, so one still fits a phone. */
private const val WIDEST_CELL = 280.0

@Composable
private fun CardScope.Cells(element: CardElement) {
    val children = element.shown()
    CardCells(
        count = children.size,
        columns = (element.number("columns") ?: 2.0).coerceIn(1.0, 12.0).toInt(),
        least = (element.number("minChildWidth") ?: 0.0).coerceIn(0.0, WIDEST_CELL).dp,
        gap = element.space("gap") ?: 12.dp,
        knowSizes = remember(element) { children.all { knowsSize(it.value) } },
        modifier = Modifier.fillMaxWidth(),
    ) { n -> Draw(children[n].value, children[n].index) }
}

/** `Box`: a row or a column with its own fill, size and corners. */
@Composable
private fun CardScope.Boxed(element: CardElement) {
    val colors = TroupeTheme.colors
    val fill = cardFill(colors, element.text("background"))
    val shape = RoundedCornerShape(element.radius() ?: 0.dp)
    val children = element.shown()
    val tall = element.length("height") as? CardLength.Fixed
    val wide = when (val width = element.length("width")) {
        is CardLength.Fixed -> Modifier.width(width.size)
        is CardLength.Share -> Modifier.fillMaxWidth(width.part)
        null -> Modifier
    }
    val frame = wide
        // Words may need more than the height a program gave them.
        .then(if (tall == null) Modifier else if (children.isEmpty()) Modifier.height(tall.size) else Modifier.heightIn(min = tall.size))
        .then(if (element.radius() != null) Modifier.clip(shape) else Modifier)
        .then(if (fill != null) Modifier.background(fill) else Modifier)
        .then(if (element.on("border")) Modifier.border(TroupeHairline.Regular, colors.border, shape) else Modifier)
        .padding(element.space("padding") ?: 0.dp)
    WithCardInk(if (fill == null) cardInk() else cardInk().on(fill)) {
        if (element.text("direction") == "row") {
            Flex(element, children, gap = 0.dp, align = Beside.Stretch, wraps = element.on("wrap"), modifier = frame)
        } else {
            val gap = element.space("gap") ?: 12.dp
            val vertical = when (element.text("justify")) {
                "center" -> Arrangement.spacedBy(gap, Alignment.CenterVertically)
                "end" -> Arrangement.spacedBy(gap, Alignment.Bottom)
                "between" -> if (tall != null) Arrangement.SpaceBetween else Arrangement.spacedBy(gap)
                else -> Arrangement.spacedBy(gap)
            }
            Lines(element, gap, frame, vertical = vertical)
        }
    }
}

/** `Form`: its fields go with what its buttons send, once every rule passes. */
@Composable
private fun CardScope.Form(element: CardElement) {
    val name = page.widget(element, place)
    Lines(element, 16.dp, Modifier.fillMaxWidth(), form = remember(name) { CardFormFields(name) })
}

/** `Carousel`: its items on one line that scrolls. */
@Composable
private fun CardScope.Carousel(element: CardElement) {
    val width = (element.number("itemWidth") ?: 240.0).coerceIn(80.0, 640.0).dp
    Row(
        Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(element.space("gap") ?: 12.dp),
    ) {
        element.shown().forEach { (n, child) ->
            key(n) { Box(Modifier.width(width), propagateMinConstraints = true) { Draw(child, n) } }
        }
    }
}
