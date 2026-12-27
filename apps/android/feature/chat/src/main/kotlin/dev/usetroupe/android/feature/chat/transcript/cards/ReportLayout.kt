package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.CollectionInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.collectionInfo
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.cards.CardEdit
import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardSlot
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.transcript.markdown.LocalMarkdownActions
import dev.usetroupe.android.feature.chat.work.DisclosureChevron

/** Boxes, lines, tabs and folds of the standard list. */
internal val ReportLayout: Map<String, CardDrawing> = drawings {
    draw("Stack") { Flow(it) }
    draw("Card") { SourcedCard(it) }
    draw("CardHeader") { Headed(it.text("title"), it.text("subtitle"), titleStyle("md")) }
    draw("InlineHeader") { Headed(it.text("heading"), it.text("description"), titleStyle("sm")) }
    draw("Separator") { Separator(upright = it.text("orientation") == "vertical") }
    draw("Tabs") { Tabs(it) }
    draw("Accordion") { Folds(it) }
    draw("SectionBlock") { Sections(it) }
    draw("Steps") { Steps(it) }
    draw("Carousel") { Slides(it) }
    draw("Modal") { Dialog(it) }
}

@Composable
private fun Separator(upright: Boolean) {
    val line = if (upright) Modifier.width(TroupeHairline.Regular).height(20.dp) else Modifier.fillMaxWidth().height(TroupeHairline.Regular)
    Box(line.background(TroupeTheme.colors.border))
}

/** [content] in the look a `variant` names: a box with an edge, a sunken one, or nothing around it. */
@Composable
internal fun Framed(look: String, padding: Dp, modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    val colors = TroupeTheme.colors
    val sunk = look == "sunk"
    if (look == "clear") {
        Box(modifier, propagateMinConstraints = true) { content() }
        return
    }
    val fill = if (sunk) colors.muted.copy(alpha = 0.4f) else colors.card
    WithCardInk(cardInk().on(fill)) {
        Box(
            modifier
                .background(fill, TroupeRadii.XlShape)
                .then(if (sunk) Modifier else Modifier.border(TroupeHairline.Regular, colors.border, TroupeRadii.XlShape))
                .padding(if (sunk) padding.coerceAtMost(12.dp) else padding),
            propagateMinConstraints = true,
        ) { content() }
    }
}

/** What a card cites. */
internal data class Source(val title: String, val url: String)

/** The sources that a `[1]` in the text here counts to. */
internal val LocalSources = compositionLocalOf<List<Source>> { emptyList() }

private fun sourcesOf(card: CardElement): List<Source> =
    // An older order of the props has them where the look is.
    card.fields(if (card["variant"] is CardValue.Items) "variant" else "sources").map {
        val (title, from) = it.text("title") to it.text("sourceName")
        Source(if (from.isEmpty() || from == title) title else "$title ($from)", it.text("url").trim())
    }

/** `Card`. With sources, `[1]` in the texts inside it cites one, and they are listed under it. */
@Composable
private fun CardScope.SourcedCard(element: CardElement) {
    val sources = remember(element) { sourcesOf(element) }
    Framed(element.text("variant"), 16.dp, Modifier.fillMaxWidth()) {
        if (sources.isEmpty()) {
            Flow(element)
        } else {
            CompositionLocalProvider(LocalSources provides sources) {
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Flow(element)
                    SourceList(sources)
                }
            }
        }
    }
}

@Composable
private fun SourceList(sources: List<Source>) {
    val actions = LocalMarkdownActions.current
    val ink = cardInk()
    val words = TroupeTheme.typography.caption
    Column(Modifier.fillMaxWidth().semantics { collectionInfo = CollectionInfo(sources.size, 1) }) {
        CardWords("Sources", TroupeTheme.typography.button, modifier = Modifier.semantics { heading() })
        sources.forEachIndexed { n, source ->
            val linked = isWeb(source.url)
            val press = if (linked) {
                Modifier
                    .clickable(interactionSource = null, indication = null, role = Role.Button, onClickLabel = "Open link") { actions.onExternalLink(source.url) }
                    .heightIn(min = 48.dp)
            } else {
                Modifier
            }
            Row(Modifier.fillMaxWidth().then(press).padding(vertical = 4.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                CardWords("${n + 1}", words, ink.quiet)
                CardWords(source.title, words, if (linked) TroupeTheme.colors.primary.readableOn(ink.ground) else ink.quiet, Modifier.weight(1f))
            }
        }
    }
}

private fun gapOf(name: String): Dp = when (name) {
    "none" -> 0.dp
    "xs" -> 4.dp
    "s" -> 8.dp
    "l" -> 16.dp
    "xl" -> 24.dp
    "2xl" -> 32.dp
    else -> 12.dp
}

/** Whether [value] takes room where it stands. */
private fun CardScope.shows(value: CardValue): Boolean = when (value) {
    is CardElement -> value.name != "Modal" && (value.name != "Callout" || shown(value))
    is CardValue.Text -> value.value.isNotBlank()
    is CardValue.Num -> true
    else -> false
}

/** Whether a component with a `visible` flag is to be seen. */
internal fun CardScope.shown(element: CardElement): Boolean = element["visible"] == null || page.flag(element, "visible")

/** Components that keep their own width in a row; the rest share it. */
private val Narrow = setOf("Tag", "TagBlock", "TextContent", "Separator", "Button", "Buttons", "IconButton", "Icon", "Label")

/** The width from which a child shares a row. */
private val SHARE = 160.dp

/** `Stack` and what is in a `Card`. A row breaks into more lines: on a phone its cards sit one above the other. */
@Composable
private fun CardScope.Flow(element: CardElement) {
    val gap = gapOf(element.text("gap"))
    val align = element.text("align")
    val children = element.children
    if (element.text("direction") != "row") {
        Parts(children, gap, align)
        return
    }
    val inLine = children.withIndex().filter { shows(it.value) }
    CardFlex(
        flex = inLine.map { (_, child) ->
            val sized = tellsSize(child)
            if (child is CardElement && child.name !in Narrow) {
                FlexChild(grow = 1f, shrinks = true, basis = CardLength.Fixed(SHARE), knowsSize = sized)
            } else {
                FlexChild(shrinks = true, knowsSize = sized)
            }
        },
        gap = gap,
        justify = when (val justify = element.text("justify")) {
            "around", "evenly" -> Across.Between
            else -> across(justify)
        },
        align = if (align == "baseline") Beside.Start else beside(align, Beside.Stretch),
        wraps = true,
        modifier = Modifier.fillMaxWidth(),
    ) { n -> Draw(inLine[n].value, inLine[n].index) }
    children.forEachIndexed { n, child -> if (child is CardElement && child.name == "Modal") Draw(child, n) }
}

/** [values] one above the other. What shows nothing takes no room. */
@Composable
internal fun CardScope.Parts(values: List<CardValue>, gap: Dp = 12.dp, align: String = "", modifier: Modifier = Modifier) {
    Column(
        modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(gap),
        horizontalAlignment = when (align) {
            "center" -> Alignment.CenterHorizontally
            "end" -> Alignment.End
            else -> Alignment.Start
        },
    ) {
        Aligned(align) {
            values.forEachIndexed { n, value -> key(n) { Draw(value, n) } }
        }
    }
}

@Composable
private fun Headed(title: String, under: String, style: TextStyle) {
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        if (title.isNotEmpty()) CardWords(title, style, modifier = Modifier.semantics { heading() })
        if (under.isNotEmpty()) CardWords(under, color = cardInk().quiet)
    }
}

/** What is open in [widget], a moment ahead of the page. */
private fun CardScope.picked(widget: String, default: Int?): Int? = face.now().pick(widget, default)

@Composable
private fun CardScope.Tabs(element: CardElement) {
    val tabs = element.elements("items", "TabItem")
    if (tabs.isEmpty()) return
    val widget = page.widget(element, place)
    val active = (picked(widget, 0) ?: 0).coerceIn(tabs.indices)
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        TabStrip(tabs.map { it.text("trigger") }, active) { edit(CardEdit.Open(widget, it)) }
        key(active) { at(active).Parts(opened(tabs[active].items("content"))) }
    }
}

/** The names of the tabs on one track, which scrolls when they are more than fit. */
@Composable
private fun TabStrip(names: List<String>, active: Int, onPick: (Int) -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .clip(TroupeRadii.XlShape)
            .background(colors.muted)
            .horizontalScroll(rememberScrollState())
            .padding(4.dp)
            .selectableGroup(),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        names.forEachIndexed { n, name ->
            val picked = n == active
            Box(
                Modifier
                    .heightIn(min = 44.dp)
                    .widthIn(max = 240.dp)
                    .clip(RoundedCornerShape(9.dp))
                    .background(colors.foreground.copy(alpha = if (picked) 0.10f else 0f))
                    .selectable(picked, interactionSource = null, indication = null, role = Role.Tab) { onPick(n) }
                    .padding(horizontal = 12.dp, vertical = 8.dp),
                contentAlignment = Alignment.Center,
            ) { CardWords(name, TroupeTheme.typography.button, if (picked) colors.foreground else colors.mutedForeground) }
        }
    }
}

/** `Accordion`: one part open at the most. */
@Composable
private fun CardScope.Folds(element: CardElement) {
    val widget = page.widget(element, place)
    val open = picked(widget, null)
    FoldList(element.elements("items", "AccordionItem"), isOpen = { it == open }) { n -> edit(CardEdit.Open(widget, n.takeIf { it != open })) }
}

/**
 * `SectionBlock`: any number of parts open at once. All are while the reply arrives; after that the
 * first one, until the reader opens another.
 */
@Composable
private fun CardScope.Sections(element: CardElement) {
    val sections = element.elements("sections", "SectionItem")
    if (element["isFoldable"] == CardValue.Bool(false)) {
        Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            sections.forEachIndexed { n, section ->
                key(n) {
                    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        CardWords(section.text("trigger"), titleStyle("sm"), modifier = Modifier.semantics { heading() })
                        at(n).Parts(opened(section.items("content")))
                    }
                }
            }
        }
        return
    }
    val widget = page.widget(element, place)
    val isOpen = { n: Int -> picked("$widget#$n", n.takeIf { streaming || n == 0 }) != null }
    FoldList(sections, isOpen) { n -> edit(CardEdit.Open("$widget#$n", if (isOpen(n)) null else n)) }
}

@Composable
private fun CardScope.FoldList(items: List<CardElement>, isOpen: (Int) -> Boolean, onPress: (Int) -> Unit) {
    val line = TroupeTheme.colors.border
    Column(Modifier.fillMaxWidth()) {
        items.forEachIndexed { n, item ->
            key(n) {
                val open = isOpen(n)
                Row(
                    Modifier
                        .fillMaxWidth()
                        .clickable(interactionSource = null, indication = null, role = Role.Button) { onPress(n) }
                        .semantics { stateDescription = if (open) "Expanded" else "Collapsed" }
                        .heightIn(min = 48.dp)
                        .padding(vertical = 12.dp),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    CardWords(item.text("trigger"), TroupeTheme.typography.button, modifier = Modifier.weight(1f))
                    DisclosureChevron(open, size = 16.dp, tint = cardInk().quiet, icon = TroupeIcons.ChevronDown, openAngle = 180f)
                }
                if (open) at(n).Parts(opened(item.items("content")), modifier = Modifier.padding(bottom = 16.dp))
                if (n < items.lastIndex) Box(Modifier.fillMaxWidth().height(TroupeHairline.Regular).background(line))
            }
        }
    }
}

/** The height of one line of body text. Text keeps the ratio of its line to its size, where a large `sp` alone grows less. */
@Composable
private fun bodyLine(): Dp {
    val body = TroupeTheme.typography.body
    return with(LocalDensity.current) { body.fontSize.toDp() } * (body.lineHeight.value / body.fontSize.value)
}

/** A [mark] in the middle of the first line of the words beside it, whatever their size and its own. */
@Composable
internal fun OnFirstLine(mark: @Composable () -> Unit) {
    Box(Modifier.height(bodyLine()).wrapContentHeight(unbounded = true)) { mark() }
}

/** A number in a disc, as tall as the first line of the words beside it. */
@Composable
internal fun NumberDisc(number: Int) {
    val line = bodyLine()
    Box(
        Modifier.widthIn(min = line).height(line).background(TroupeTheme.colors.muted, TroupeRadii.Full).padding(horizontal = 4.dp),
        contentAlignment = Alignment.Center,
    ) { CardWords("$number", TroupeTheme.typography.numeric, TroupeTheme.colors.foreground, maxLines = 1) }
}

@Composable
private fun CardScope.Steps(element: CardElement) {
    val steps = element.elements("items", "StepsItem")
    Column(
        Modifier.fillMaxWidth().semantics { collectionInfo = CollectionInfo(steps.size, 1) },
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        steps.forEachIndexed { n, step ->
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                NumberDisc(n + 1)
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    CardWords(step.text("title"), titleStyle("sm"))
                    if (step.text("details").isNotEmpty()) Rich(step.text("details"), color = cardInk().quiet)
                }
            }
        }
    }
}

/** How wide one slide is; the next one shows at the edge of a phone. */
private val SLIDE = 280.dp

/** `Carousel`: each list of components is one slide. */
@Composable
private fun CardScope.Slides(element: CardElement) {
    val look = element.text("variant").ifEmpty { "card" }
    val slides = element.items("children").withIndex().filter { it.value != CardValue.Null }
    val level = remember(element) { slides.all { tellsSize(it.value) } }
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState())) {
        Row(
            if (level) Modifier.height(IntrinsicSize.Max) else Modifier,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            slides.forEach { (n, slide) ->
                key(n) {
                    Framed(look, 16.dp, Modifier.width(SLIDE).then(if (level) Modifier.fillMaxHeight() else Modifier)) {
                        at(n).Parts((slide as? CardValue.Items)?.items?.let { opened(it) } ?: listOf(slide))
                    }
                }
            }
        }
    }
}

/** `Modal`: its children in a sheet over the chat while its `$name` is true. */
@Composable
private fun CardScope.Dialog(element: CardElement) {
    val slot = (element["open"] as? CardValue.Bind)?.let { CardSlot.State(it.name) } ?: return
    val closing = face.now().entered(slot) == CardValue.Bool(false)
    val fills = remember(element) {
        CardLimits(emptySet()).run {
            element.children.forEach { if (it is CardElement) keep(it, depth = 1) }
            filled < 2
        }
    }
    val own = CardScope(CardFace(page, streaming, fills, face.now, face.edit, face.press), place, form)
    CardSheet(
        open = page.flag(element, "open") && !closing,
        title = element.text("title"),
        onClose = { edit(CardEdit.Write(slot, CardValue.Bool(false))) },
    ) { own.Parts(element.children, modifier = Modifier.padding(horizontal = 16.dp)) }
}
