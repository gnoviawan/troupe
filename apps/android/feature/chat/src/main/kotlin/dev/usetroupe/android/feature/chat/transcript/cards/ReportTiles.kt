package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.semantics.CollectionInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.collectionInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardRun
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.words
import dev.usetroupe.android.core.design.INTER_NUMERIC_FEATURES
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme

private val TileNames = listOf("SnippetCard", "OverviewCard", "ContextCard", "CompositeCard", "VisualCard")

/** Follow-ups, lines to press, and the blocks of small cards with what is on them. */
internal val ReportTiles: Map<String, CardDrawing> = drawings {
    draw("FollowUpBlock") { FollowUps(it) }
    draw("FollowUpItem") { FollowUp(it.text("text")) }
    draw("ListBlock") { PressList(it) }
    draw("Text") { Value(it, bold = false) }
    draw("BoldText") { Value(it, bold = true) }
    draw("IconText") { IconBeside(it) }
    draw("ImageText") {
        val side = (it.number("imageSize") ?: 40.0).coerceIn(16.0, 120.0).dp
        Titled(it) { Box(Modifier.width(side)) { Picture(it.text("src"), it.text("alt"), ratio = 1.0, radius = 8.dp, whole = false) } }
    }
    draw("ImageTextLarge") {
        Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Picture(it.text("src"), it.text("alt"), ratio = 16.0 / 9, radius = 8.dp, whole = false)
            Titles(it)
        }
    }
    draw("MetricIndicatorInline", "MetricIndicatorWithStrikethrough") { Metric(it) }
    draw(*TileNames.map { "${it}Block" }.toTypedArray()) { Tiles(it) }
    draw(*TileNames.map { "${it}Item" }.toTypedArray()) { item -> Framed("card", 12.dp, Modifier.fillMaxWidth()) { Face(item) } }
}

/** A whole line or card that a press runs, or nothing where it can do nothing. */
@Composable
private fun CardScope.pressed(run: CardRun?, shape: Shape): Modifier {
    if (run == null) return Modifier
    val interaction = remember { MutableInteractionSource() }
    val down by interaction.collectIsPressedAsState()
    return Modifier
        .heightIn(min = 48.dp)
        .clip(shape)
        .background(if (down) cardInk().fore.copy(alpha = 0.05f) else Color.Transparent)
        .clickable(interaction, indication = null, role = Role.Button) { press(run) }
}

/** `FollowUpBlock`: what the reader may ask next. */
@Composable
private fun CardScope.FollowUps(element: CardElement) {
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        opened(element.items("items")).forEachIndexed { n, item ->
            val said = if (item is CardElement) item.text("text") else item.words()
            if (said.isNotEmpty()) key(n) { FollowUp(said) }
        }
    }
}

@Composable
private fun CardScope.FollowUp(said: String) {
    val run = if (streaming) null else CardRun(page.card, page.program, plan = null, label = said, checks = false)
    Row(
        Modifier
            .fillMaxWidth()
            .then(pressed(run, TroupeRadii.LgShape))
            .border(TroupeHairline.Regular, TroupeTheme.colors.border, TroupeRadii.LgShape)
            .padding(horizontal = 12.dp, vertical = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        CardWords(said, modifier = Modifier.weight(1f))
        Icon(TroupeIcons.ArrowRight, contentDescription = null, tint = cardInk().quiet, modifier = Modifier.padding(top = 4.dp).size(16.dp))
    }
}

/** `ListBlock`: numbered lines, or lines with a picture. One with an action is a button. */
@Composable
private fun CardScope.PressList(element: CardElement) {
    val small = element.text("size") == "small"
    val pictures = element.text("variant") == "image"
    val type = TroupeTheme.typography
    val quiet = cardInk().quiet
    val items = element.elements("items", "ListItem")
    Column(Modifier.fillMaxWidth().semantics { collectionInfo = CollectionInfo(items.size, 1) }) {
        items.forEachIndexed { n, item ->
            val run = page.run(item, item.text("title"), plainSends = false)
            Row(
                Modifier.fillMaxWidth().then(pressed(run, TroupeRadii.LgShape)).padding(vertical = if (small) 4.dp else 8.dp),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                val image = (item["image"] as? CardValue.Fields)?.takeIf { pictures }
                if (image == null) {
                    NumberDisc(n + 1)
                } else {
                    Box(Modifier.width(if (small) 32.dp else 44.dp)) { Picture(image.text("src"), image.text("alt"), ratio = 1.0, radius = 6.dp, whole = false) }
                }
                Column(Modifier.weight(1f)) {
                    CardWords(item.text("title"), if (small) type.body else type.button)
                    if (item.text("subtitle").isNotEmpty()) CardWords(item.text("subtitle"), type.caption, quiet)
                }
                if (run != null) {
                    if (item.text("actionLabel").isNotEmpty()) CardWords(item.text("actionLabel"), type.caption, quiet, Modifier.widthIn(max = 120.dp))
                    Icon(TroupeIcons.ChevronRight, contentDescription = null, tint = quiet, modifier = Modifier.size(16.dp))
                }
            }
        }
    }
}

private fun TextStyle.figures(on: Boolean = true): TextStyle = if (on) copy(fontFeatureSettings = INTER_NUMERIC_FEATURES) else this

/** `Text` and `BoldText`: a value, and what is under it. */
@Composable
private fun Value(element: CardElement, bold: Boolean) {
    val colors = TroupeTheme.colors
    val base = when (element.text("size")) {
        "md" -> TroupeTheme.typography.field
        "lg" -> titleStyle("xl")
        else -> TroupeTheme.typography.body
    }
    val under = element.text("subtext")
    val kind = element.text("subtextVariant")
    val ink = when {
        kind == "metric" && under.startsWith("+") -> colors.success.readableOn(cardInk().ground)
        kind == "metric" && (under.startsWith("-") || under.startsWith("−")) -> colors.destructive.readableOn(cardInk().ground)
        else -> cardInk().quiet
    }
    Column {
        CardWords(
            element.text("value"),
            base.copy(fontWeight = if (bold) FontWeight.SemiBold else FontWeight.Normal).figures(element.text("variant") == "number"),
        )
        if (under.isNotEmpty()) CardWords(under, TroupeTheme.typography.caption.figures(kind != "text"), ink)
    }
}

@Composable
private fun Titles(element: CardElement, modifier: Modifier = Modifier) {
    Column(modifier) {
        CardWords(element.text("title"), if (element.on("bold")) titleStyle("sm") else TroupeTheme.typography.button)
        if (element.text("subtitle").isNotEmpty()) CardWords(element.text("subtitle"), TroupeTheme.typography.caption, cardInk().quiet)
    }
}

/** [mark] with the titles of [element] beside it, or under it. */
@Composable
private fun Titled(element: CardElement, mark: @Composable () -> Unit) {
    if (element.text("layout") == "vertical") {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            mark()
            Titles(element)
        }
    } else {
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
            mark()
            Titles(element, Modifier.weight(1f, fill = false))
        }
    }
}

@Composable
private fun IconBeside(element: CardElement) {
    val colors = TroupeTheme.colors
    val size = when (element.text("iconSize")) {
        "xs" -> 12.dp
        "s", "sm" -> 14.dp
        "l", "lg" -> 20.dp
        "xl" -> 24.dp
        else -> 16.dp
    }
    val look = element.text("iconVariant")
    val (ink, fill) = when (look) {
        "inverted", "filled" -> colors.background to colors.foreground
        "info", "success", "warning", "danger" -> (cardColor(colors, look) ?: colors.foreground) to (cardFill(colors, look) ?: colors.muted)
        else -> colors.foreground to colors.muted
    }
    Titled(element) {
        Box(Modifier.size(size * 2).background(fill, TroupeRadii.LgShape), contentAlignment = Alignment.Center) {
            element.inner("icon")?.let { Icon(iconOf(it), contentDescription = null, tint = ink, modifier = Modifier.size(size)) }
        }
    }
}

/** A value with how it moved. The arrow and the sign say which way; the colour only helps. */
@Composable
private fun Metric(element: CardElement) {
    val colors = TroupeTheme.colors
    val caption = TroupeTheme.typography.caption
    val before = element.text("previousValue")
    val trend = element["trend"] as? CardValue.Fields
    val inline = element.name == "MetricIndicatorInline"
    val under = element.text("subtext")
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), itemVerticalAlignment = Alignment.CenterVertically) {
            CardWords(element.text("value"), titleStyle("xl").figures())
            if (before.isNotEmpty()) {
                CardWords(
                    before,
                    caption.copy(textDecoration = TextDecoration.LineThrough).figures(),
                    cardInk().quiet,
                    Modifier.semantics { contentDescription = "Before: $before" },
                )
            }
            if (trend != null) {
                val up = trend.text("direction") != "down"
                val ink = (if (up) colors.success else colors.destructive).readableOn(cardInk().ground)
                Row(horizontalArrangement = Arrangement.spacedBy(2.dp), verticalAlignment = Alignment.CenterVertically) {
                    Icon(if (up) TroupeIcons.ArrowUp else TroupeIcons.ArrowDown, contentDescription = null, tint = ink, modifier = Modifier.size(14.dp))
                    CardWords("${if (up) "+" else "−"}${trend.text("value").trimStart('-', '+')}%", TroupeTheme.typography.button.figures(), ink)
                }
            }
            if (inline && under.isNotEmpty()) CardWords(under, caption, cardInk().quiet)
        }
        if (!inline && under.isNotEmpty()) CardWords(under, caption, cardInk().quiet)
    }
}

/** What the agent hears of the card at [index] that was pressed: its place, its id and its words. */
internal fun aboutTile(item: CardElement, index: Int): Map<String, CardValue> {
    fun first(props: List<String>, at: CardElement?) = props.firstNotNullOfOrNull { prop -> at?.text(prop)?.ifEmpty { null } }.orEmpty()
    val head = listOf("lhs", "top", "header", "title", "body").firstNotNullOfOrNull(item::inner)
    val value = listOf("rhs", "bottom").firstNotNullOfOrNull(item::inner)
    val known = listOf(
        "itemId" to item.text("id"),
        "itemTitle" to item.text("title").ifEmpty { first(listOf("title", "value", "text", "alt"), head) },
        "itemSubtitle" to first(listOf("subtitle", "subtext"), head),
        "itemValue" to first(listOf("value"), value),
    )
    return mapOf("itemIndex" to CardValue.Num(index.toDouble())) + known.filter { it.second.isNotEmpty() }.map { (name, words) -> name to CardValue.Text(words) }
}

private val TILE = 200.dp
private val TILE_SLIDE = 240.dp

/** A block of cards: two to a line where they fit, or one line that scrolls. */
@Composable
private fun CardScope.Tiles(element: CardElement) {
    val items = element.elements("items", element.name.removeSuffix("Block") + "Item")
    val gap = (element.number("gap") ?: 12.0).coerceIn(0.0, 48.0).dp
    val sized = remember(element) { items.all(::tellsSize) }
    val tile = @Composable { n: Int, modifier: Modifier ->
        val item = items[n]
        val run = remember(page, item) {
            val about = aboutTile(item, n)
            val label = listOf("itemTitle", "itemId").firstNotNullOfOrNull { about[it]?.words() } ?: "Card ${n + 1}"
            page.run(item.recast(item.name, "action" to (element["action"] ?: CardValue.Null)), label, plainSends = false, item = about)
        }
        val look = if (item.text("bgColor") == "gray") "sunk" else "card"
        Framed(look, 12.dp, modifier.then(pressed(run, TroupeRadii.XlShape))) { at(n).Face(item) }
    }
    if (element.text("layout") == "carousel") {
        Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState())) {
            Row(if (sized) Modifier.height(IntrinsicSize.Max) else Modifier, horizontalArrangement = Arrangement.spacedBy(gap)) {
                items.indices.forEach { n -> key(n) { tile(n, Modifier.width(TILE_SLIDE).then(if (sized) Modifier.fillMaxHeight() else Modifier)) } }
            }
        }
    } else {
        CardCells(items.size, columns = 2, least = TILE, gap = gap, knowSizes = sized, modifier = Modifier.fillMaxWidth()) { n -> tile(n, Modifier) }
    }
}

/** What is on one card of a block. */
@Composable
private fun CardScope.Face(item: CardElement) {
    val stacked = Modifier.fillMaxWidth()
    when (item.name) {
        "SnippetCardItem" -> Row(stacked, Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
            Box(Modifier.weight(1f)) { Draw(item["lhs"], "lhs") }
            Box(Modifier.widthIn(max = 160.dp)) { Draw(item["rhs"], "rhs") }
        }
        "OverviewCardItem" -> Column(stacked, Arrangement.SpaceBetween) {
            Draw(item["top"], "top")
            if (item.inner("bottom") != null) Box(Modifier.padding(top = 12.dp)) { Draw(item["bottom"], "bottom") }
        }
        "ContextCardItem" -> Column(stacked, Arrangement.spacedBy(8.dp)) {
            Backdrop(item)
            if (item.inner("title") != null) Draw(item["title"], "title") else if (item.text("title").isNotEmpty()) CardWords(item.text("title"), TroupeTheme.typography.button, cardInk().quiet)
            if (item.text("body").isNotEmpty()) Rich(item.text("body"), TroupeTheme.typography.button)
        }
        "VisualCardItem" -> Column(stacked, Arrangement.spacedBy(8.dp)) {
            Backdrop(item)
            Draw(item["tag"], "tag")
            Draw(item["body"], "body")
        }
        // A taller card beside it leaves the prices of the two on one line.
        else -> Column(stacked, Arrangement.SpaceBetween) {
            Column(stacked, Arrangement.spacedBy(12.dp)) {
                Draw(item["header"], "header")
                opened(item.items("body")).forEachIndexed { n, part -> key(n) { Draw(part, n) } }
            }
            val footer = item["footer"] as? CardValue.Fields
            if (footer != null) {
                FlowRow(stacked.padding(top = 12.dp), Arrangement.SpaceBetween, Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                    Draw(footer["price"], "price")
                    Draw(footer["button"], "button")
                }
            }
        }
    }
}

@Composable
private fun Backdrop(item: CardElement) {
    if (item.text("bgImageSrc").isNotEmpty()) Picture(item.text("bgImageSrc"), item.text("bgImageAlt"), ratio = 16.0 / 10, radius = 8.dp, whole = false)
}
