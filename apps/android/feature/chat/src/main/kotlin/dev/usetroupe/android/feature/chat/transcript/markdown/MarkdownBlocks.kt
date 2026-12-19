package dev.usetroupe.android.feature.chat.transcript.markdown

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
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
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.ContentMemo
import kotlinx.coroutines.delay

/**
 * An assistant reply's markdown (`AgentProse`, `chat-agent-prose.tsx:253-403`). [markdown] is the
 * raw reply; while [streaming] it is committed at most every 100ms, parsed incrementally (settled
 * blocks keep their instances, so Compose skips them) and new words fade in. Reduced motion shows
 * words at once.
 */
@Composable
fun AgentProse(
    markdown: String,
    streaming: Boolean,
    modifier: Modifier = Modifier,
    filePathLinks: Boolean = true,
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
        MarkdownBlocks(blocks, caret = streaming, animate = animate, modifier = modifier)
    }
}

private data class SettledMarkdown(val source: String, val filePathLinks: Boolean)

/**
 * Parsed settled replies by content. A row's `remember` is lost when it scrolls out of the list,
 * when its key changes (the cached render's keys differ from the host page's) and when the chat is
 * reopened; the parse is not. A streaming reply is never cached: its text changes every commit.
 */
internal object MarkdownMemo {
    val settled = ContentMemo<Any, List<MdBlock>>(128)
}

/** The blocks of a settled reply: from [MarkdownMemo] when this text was parsed before, else [parse]. */
internal fun settledMarkdown(source: String, filePathLinks: Boolean, parse: () -> List<MdBlock>): List<MdBlock> =
    MarkdownMemo.settled.getOrPut(SettledMarkdown(source, filePathLinks), parse)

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
        val wait = intervalMs - (System.nanoTime() / 1_000_000L - lastCommit)
        if (wait > 0) delay(wait)
        shown = text
        lastCommit = System.nanoTime() / 1_000_000L
    }
    return if (streaming) shown else text
}

/** Root text: `text-sm leading-normal` = 15/22.5 on a phone (`chat-agent-prose.tsx:378`). */
@Composable
internal fun proseStyle(): TextStyle = TroupeTheme.typography.body.copy(lineHeight = 22.5.sp)

/** `hN` sizes and leadings (Streamdown `MarkdownH1..H6`, the effective values in the spec). */
@Composable
private fun headingStyle(level: Int): TextStyle {
    val (size, line) = when (level) {
        1 -> 30 to 36
        2 -> 24 to 32
        3 -> 20 to 28
        4 -> 18 to 28
        5 -> 16 to 24
        else -> 15 to 24
    }
    return TroupeTheme.typography.body.copy(fontSize = size.sp, lineHeight = line.sp, fontWeight = FontWeight.SemiBold)
}

/**
 * Space between two sibling blocks. Spacing follows what renders in screenshot 06: 16dp by default
 * (Streamdown root `space-y-4`); headings 24dp above and 8dp below; a rule 24dp each side; a code
 * block keeps 16dp margins of its own on top of the gap; a table's `my-1` pulls it to 4dp under
 * a blockquote.
 */
internal fun blockGap(previous: MdBlock, next: MdBlock): Dp = when {
    next is MdHeading -> 24.dp
    previous is MdHeading -> 8.dp
    previous is MdThematicBreak || next is MdThematicBreak -> 24.dp
    previous is MdCodeBlock -> 32.dp
    next is MdCodeBlock -> 16.dp
    next is MdTable && previous is MdBlockquote -> 4.dp
    else -> 16.dp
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
) {
    Column(modifier) {
        blocks.forEachIndexed { index, block ->
            if (index > 0) Spacer(Modifier.height(gap(blocks[index - 1], block)))
            key(index) {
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

@Composable
private fun MarkdownBlock(block: MdBlock, caret: Boolean, animate: Boolean, prefix: AnnotatedString?) {
    val colors = TroupeTheme.colors
    val actions = LocalMarkdownActions.current
    val color = LocalProseColor.current.takeOrElse { colors.foreground }
    when (block) {
        is MdParagraph -> {
            val single = block.inlines.singleOrNull()
            if (single is MdImage && prefix == null) {
                SingleImage(single)
            } else {
                val prose = remember(block, colors, actions, prefix) { buildProse(block.inlines, colors, actions, prefix) }
                ProseText(prose, proseStyle(), color, colors, Modifier.fillMaxWidth(), caret = caret, animate = animate)
            }
        }
        is MdHeading -> {
            val prose = remember(block, colors, actions, prefix) { buildProse(block.inlines, colors, actions, prefix) }
            ProseText(
                prose,
                headingStyle(block.level),
                color,
                colors,
                Modifier.fillMaxWidth().semantics { heading() },
                caret = caret,
                animate = animate,
            )
        }
        is MdList -> MarkdownList(block, caret, animate, prefix)
        is MdBlockquote -> {
            val bar = colors.border
            Column(
                Modifier
                    .fillMaxWidth()
                    .drawBehind { drawRect(bar, size = Size(4.dp.toPx(), size.height)) }
                    .padding(start = 20.dp),
            ) {
                CompositionLocalProvider(LocalProseColor provides colors.mutedForeground) {
                    MarkdownBlocks(block.blocks, caret = caret, animate = animate, firstPrefix = prefix)
                }
            }
        }
        MdThematicBreak -> Box(Modifier.fillMaxWidth().height(1.dp).background(colors.border))
        is MdCodeBlock -> CodeBlockView(block)
        is MdTable -> MarkdownTableView(block)
        is MdGallery -> GalleryStrip(block.images)
    }
}

/**
 * `ul`/`ol` with `list-inside`: the marker sits in the first line's flow, 20dp padding (24dp when
 * nested), `li` `py-1` (Streamdown `MarkdownUl/Ol/Li`).
 */
@Composable
private fun MarkdownList(list: MdList, caret: Boolean, animate: Boolean, prefix: AnnotatedString?) {
    Column(Modifier.fillMaxWidth()) {
        if (prefix != null) {
            // A list that opens a list item: the outer marker gets its own line.
            ProseText(ProseString(prefix, emptyList()), proseStyle(), LocalProseColor.current, TroupeTheme.colors)
        }
        list.items.forEachIndexed { index, item ->
            val marker = AnnotatedString.Builder().apply {
                if (list.ordered) append("${list.start + index}. ") else append("• ")
                when (item.task) {
                    null -> Unit
                    true -> {
                        appendInlineContent(INLINE_TASK_DONE, "\u2611")
                        append(" ")
                    }
                    false -> {
                        appendInlineContent(INLINE_TASK_OPEN, "\u2610")
                        append(" ")
                    }
                }
            }.toAnnotatedString()
            val lastItem = index == list.items.lastIndex
            Box(Modifier.fillMaxWidth().padding(start = 20.dp, top = 4.dp, bottom = 4.dp)) {
                if (item.blocks.isEmpty()) {
                    ProseText(ProseString(marker, emptyList()), proseStyle(), LocalProseColor.current, TroupeTheme.colors)
                } else {
                    val first = item.blocks.first()
                    val inlineMarker = first is MdParagraph || first is MdHeading
                    if (!inlineMarker) {
                        Column {
                            ProseText(ProseString(marker, emptyList()), proseStyle(), LocalProseColor.current, TroupeTheme.colors)
                            MarkdownBlocks(item.blocks, caret = caret && lastItem, animate = animate, gap = ::listItemGap)
                        }
                    } else {
                        MarkdownBlocks(
                            item.blocks,
                            caret = caret && lastItem,
                            animate = animate,
                            gap = ::listItemGap,
                            firstPrefix = marker,
                        )
                    }
                }
            }
        }
    }
}

/** Blocks inside one list item: a nested list follows its line directly; other blocks keep 8dp. */
private fun listItemGap(previous: MdBlock, next: MdBlock): Dp = if (next is MdList) 0.dp else 8.dp

/** A lone image paragraph: the image slot, tappable to the viewer. */
@Composable
private fun SingleImage(image: MdImage) {
    val actions = LocalMarkdownActions.current
    val slot = LocalMarkdownImage.current
    slot(image) { if (image.url.isNotEmpty()) actions.onImage(listOf(image.url), 0) }
}

/**
 * Two or more images in a row (`ChatMedia.tsx:290-324`): a horizontal strip of 112dp tiles, 8dp
 * apart, 8dp above and below.
 */
@Composable
private fun GalleryStrip(images: List<MdImage>) {
    val actions = LocalMarkdownActions.current
    val urls = images.map { it.url }.filter { it.isNotEmpty() }
    Row(
        Modifier
            .fillMaxWidth()
            .padding(vertical = 8.dp)
            .horizontalScroll(rememberScrollState())
            .semantics { contentDescription = "${images.size} images" },
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        images.forEach { image ->
            GalleryTile(image) {
                val index = urls.indexOf(image.url)
                if (index >= 0) actions.onImage(urls, index)
            }
        }
    }
}
