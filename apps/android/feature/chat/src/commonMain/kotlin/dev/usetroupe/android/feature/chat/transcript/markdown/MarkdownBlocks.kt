package dev.usetroupe.android.feature.chat.transcript.markdown

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.text.appendInlineContent
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.takeOrElse
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.model.platform.uptimeMillis
import dev.usetroupe.android.feature.chat.ContentMemo
import dev.usetroupe.android.feature.chat.transcript.cards.LocalCardHooks
import dev.usetroupe.android.feature.chat.transcript.cards.ReplyCard
import dev.usetroupe.android.feature.chat.transcript.cards.cardKey
import dev.usetroupe.android.feature.chat.transcript.cards.isCard
import dev.usetroupe.android.feature.chat.transcript.media.FileChip
import dev.usetroupe.android.feature.chat.transcript.media.HtmlPreviewCard
import dev.usetroupe.android.feature.chat.transcript.media.LocalMediaPlace
import dev.usetroupe.android.feature.chat.transcript.media.ReplyMediaBlock
import dev.usetroupe.android.feature.chat.transcript.media.lightboxItems
import dev.usetroupe.android.feature.chat.transcript.media.replyMediaItem
import kotlinx.coroutines.delay

/**
 * An assistant reply's markdown (`AgentProse`, `chat-agent-prose.tsx:253-403`). [markdown] is the
 * raw reply; while [streaming] it is committed at most every 100ms, parsed incrementally (settled
 * blocks keep their instances, so Compose skips them) and new words fade in. Reduced motion shows
 * words at once. [cardId] names the message in its chat: with it, and with cards on
 * ([LocalCardHooks]), a top-level `openui` fence draws as a card.
 */
@Composable
fun AgentProse(
    markdown: String,
    streaming: Boolean,
    modifier: Modifier = Modifier,
    filePathLinks: Boolean = true,
    cardId: String? = null,
) {
    val text = rememberThrottledText(markdown, streaming)
    val parser = remember(filePathLinks) { MarkdownStreamParser(MarkdownOptions(filePathLinks = filePathLinks)) }
    val blocks = remember(parser, text, streaming) {
        if (streaming) parser.update(text, streaming = true) else settledMarkdown(text, filePathLinks) { parser.update(text, streaming = false) }
    }
    val animate = streaming && !TroupeTheme.reducedMotion
    CompositionLocalProvider(
        LocalProseStreaming provides streaming,
        LocalProseColor provides TroupeTheme.colors.foreground,
    ) {
        MarkdownBlocks(blocks, caret = streaming, animate = animate, modifier = modifier, cardId = cardId)
    }
}

private data class SettledMarkdown(val source: String, val filePathLinks: Boolean, val math: Boolean)

/**
 * Parsed settled replies by content. A row's `remember` is lost when it scrolls out of the list,
 * when its key changes (the cached render's keys differ from the host page's) and when the chat is
 * reopened; the parse is not. A streaming reply is never cached: its text changes every commit.
 */
internal object MarkdownMemo {
    val settled = ContentMemo<Any, List<MdBlock>>(128)
}

/** The blocks of a settled reply: from [MarkdownMemo] when this text was parsed before, else [parse]. */
internal fun settledMarkdown(source: String, filePathLinks: Boolean, math: Boolean = false, parse: () -> List<MdBlock>): List<MdBlock> =
    MarkdownMemo.settled.getOrPut(SettledMarkdown(source, filePathLinks, math), parse)

/** Commits [text] at most every [intervalMs] while streaming; the final text commits at once. */
@Composable
internal fun rememberThrottledText(text: String, streaming: Boolean, intervalMs: Long = 100L): String {
    var shown by remember { mutableStateOf(text) }
    var lastCommit by remember { mutableLongStateOf(0L) }
    LaunchedEffect(text, streaming) {
        if (!streaming || shown == text) {
            shown = text
            return@LaunchedEffect
        }
        val wait = intervalMs - (uptimeMillis() - lastCommit)
        if (wait > 0) delay(wait)
        shown = text
        lastCommit = uptimeMillis()
    }
    return if (streaming) shown else text
}

/** Reply prose at 15/24 (mockup v2 `.ar`). */
@Composable
internal fun proseStyle(): TextStyle = TroupeTheme.typography.body.copy(lineHeight = 24.sp)

/** Heading sizes for a phone column: v2 sets `h3` at 17/24 semibold; the others step around it. */
@Composable
private fun headingStyle(level: Int): TextStyle {
    val (size, line) = when (level) {
        1 -> 20 to 28
        2 -> 18 to 26
        3 -> 17 to 24
        else -> 15 to 24
    }
    return TroupeTheme.typography.body.copy(fontSize = size.sp, lineHeight = line.sp, fontWeight = FontWeight.SemiBold)
}

/** Space between two sibling blocks: v2's 10dp column gap, plus `h3`'s 4dp top margin. */
internal fun blockGap(previous: MdBlock, next: MdBlock): Dp = when {
    next is MdHeading && previous !is MdHeading -> 14.dp
    else -> 10.dp
}

/** A run of blocks. [caret] goes on the last block, [animate] fades new words. */
@Composable
internal fun MarkdownBlocks(
    blocks: List<MdBlock>,
    caret: Boolean,
    animate: Boolean,
    modifier: Modifier = Modifier,
    gap: (MdBlock, MdBlock) -> Dp = ::blockGap,
    firstPrefix: AnnotatedString? = null,
    cardId: String? = null,
) {
    val cards = LocalCardHooks.current
    Column(modifier) {
        blocks.forEachIndexed { index, block ->
            if (index > 0) Spacer(Modifier.height(gap(blocks[index - 1], block)))
            key(index) {
                if (cardId != null && cards != null && block is MdCodeBlock && isCard(block)) {
                    ReplyCard(block, key = cardKey(cards, cardId, index), hooks = cards) { CodeBlockView(block) }
                } else {
                    MarkdownBlock(
                        block = block,
                        caret = caret && index == blocks.lastIndex,
                        animate = animate,
                        prefix = if (index == 0) firstPrefix else null,
                    )
                }
            }
        }
    }
}

@Composable
private fun MarkdownBlock(block: MdBlock, caret: Boolean, animate: Boolean, prefix: AnnotatedString?) {
    val colors = TroupeTheme.colors
    val actions = LocalMarkdownActions.current
    val color = LocalProseColor.current.takeOrElse { colors.foreground }
    when (block) {
        is MdParagraph -> {
            val single = block.inlines.singleOrNull()
            val link = if (prefix == null) standaloneLink(block) else null
            if (single is MdMath && single.display && prefix == null) {
                FormulaBlock(single.tex, color)
            } else if (link != null) {
                LinkCard(link)
            } else {
                WithPictures(block.inlines, prefix) { words, opening, last ->
                    val lone = words.singleOrNull()
                    if (lone is MdFilePath && opening == null) {
                        LoneFile(lone)
                    } else {
                        val prose = remember(words, colors, actions, opening) { buildProse(words, colors, actions, opening) }
                        ProseText(prose, proseStyle(), color, colors, Modifier.fillMaxWidth(), caret = caret && last, animate = animate)
                    }
                }
            }
        }
        is MdHeading -> WithPictures(block.inlines, prefix) { words, opening, last ->
            val prose = remember(words, colors, actions, opening) { buildProse(words, colors, actions, opening) }
            ProseText(
                prose,
                headingStyle(block.level),
                color,
                colors,
                Modifier.fillMaxWidth().semantics { heading() },
                caret = caret && last,
                animate = animate,
            )
        }
        is MdList -> MarkdownList(block, caret, animate, prefix)
        is MdBlockquote -> {
            val bar = colors.popoverEdge
            Column(
                Modifier
                    .fillMaxWidth()
                    .drawBehind { drawRect(bar, size = Size(2.dp.toPx(), size.height)) }
                    .padding(start = 14.dp),
            ) {
                CompositionLocalProvider(LocalProseColor provides colors.mutedForeground) {
                    MarkdownBlocks(block.blocks, caret = caret, animate = animate, firstPrefix = prefix)
                }
            }
        }
        MdThematicBreak -> Box(Modifier.fillMaxWidth().height(1.dp).background(colors.border))
        is MdCodeBlock -> CodeBlockView(block)
        is MdTable -> MarkdownTableView(block)
        is MdGallery -> ReplyMedia(block.images)
    }
}

/**
 * The [words] of a paragraph or heading, each run of them told whether it opens the block with
 * [prefix] and whether it ends it, with the pictures between them and those that go under it.
 */
@Composable
private fun WithPictures(
    inlines: List<MdInline>,
    prefix: AnnotatedString?,
    words: @Composable (inlines: List<MdInline>, opening: AnnotatedString?, last: Boolean) -> Unit,
) {
    val parts = remember(inlines) { partsAtPictures(inlines) }
    val under = remember(inlines) { picturesUnder(inlines) }
    if (parts == null && under.isEmpty()) return words(inlines, prefix, true)
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        val shown = parts ?: listOf(TextPart.Words(inlines))
        if (prefix != null && shown.first() is TextPart.Pictures) words(emptyList(), prefix, false)
        shown.forEachIndexed { index, part ->
            when (part) {
                is TextPart.Words -> words(part.inlines, prefix.takeIf { index == 0 }, index == shown.lastIndex)
                is TextPart.Pictures -> ReplyMedia(part.images)
            }
        }
        if (under.isNotEmpty()) ReplyMedia(under)
    }
}

/**
 * `ul`/`ol` per v2: a 20dp hanging marker lane in muted, 4dp between items, so wrapped lines align
 * with the item text rather than the marker.
 */
@Composable
private fun MarkdownList(list: MdList, caret: Boolean, animate: Boolean, prefix: AnnotatedString?) {
    val colors = TroupeTheme.colors
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        if (prefix != null) {
            // A list that opens a list item: the outer marker gets its own line.
            ProseText(ProseString(prefix, emptyList()), proseStyle(), LocalProseColor.current, colors)
        }
        list.items.forEachIndexed { index, item ->
            val marker = AnnotatedString.Builder().apply {
                when (item.task) {
                    true -> appendInlineContent(INLINE_TASK_DONE, "\u2611")
                    false -> appendInlineContent(INLINE_TASK_OPEN, "\u2610")
                    null -> append(listMarker(list, index))
                }
            }.toAnnotatedString()
            val lastItem = index == list.items.lastIndex
            Row(Modifier.fillMaxWidth()) {
                Box(Modifier.widthIn(min = ListMarkerLane).padding(end = 4.dp)) {
                    ProseText(ProseString(marker, emptyList()), proseStyle(), colors.mutedForeground, colors, softWrap = false)
                }
                MarkdownBlocks(
                    item.blocks,
                    caret = caret && lastItem,
                    animate = animate,
                    gap = ::listItemGap,
                    modifier = Modifier.weight(1f),
                )
            }
        }
    }
}

/** The marker lane with its 4dp gap: v2's `padding-left: 20px`; "10." widens it. */
private val ListMarkerLane = 16.dp

/** "•" for a bullet, "3." for the fourth item of a list starting at 0. */
internal fun listMarker(list: MdList, index: Int): String = if (list.ordered) "${list.start + index}." else "•"

/** Blocks inside one list item: a nested list follows its line directly; other blocks keep 8dp. */
private fun listItemGap(previous: MdBlock, next: MdBlock): Dp = if (next is MdList) 4.dp else 8.dp

/**
 * A reply's images, videos and audio (v2 E3, [ReplyMediaBlock]): a tap opens the lightbox on the
 * run's loadable items.
 */
@Composable
private fun ReplyMedia(images: List<MdImage>) {
    val actions = LocalMarkdownActions.current
    val place = LocalMediaPlace.current
    val items = remember(images, place) { images.map { replyMediaItem(it.url, it.alt, place) } }
    ReplyMediaBlock(items, onOpen = { index -> actions.onMedia(lightboxItems(items), index) })
}

/**
 * A paragraph that is one local file link (v2 E3/E4): an HTML page reads as the preview card, any
 * other file as a file chip. Both open the file viewer; the wire carries no size.
 */
@Composable
private fun LoneFile(file: MdFilePath) {
    val actions = LocalMarkdownActions.current
    val name = file.label.ifBlank { file.path }.substringAfterLast('/')
    val open = { actions.onFilePath(file.path, file.line) }
    if (isHtmlFile(file.path)) HtmlPreviewCard(name, onOpen = open) else FileChip(name, sizeBytes = null, onClick = open)
}

internal fun isHtmlFile(path: String): Boolean = path.substringAfterLast('.', "").lowercase() in setOf("html", "htm")
