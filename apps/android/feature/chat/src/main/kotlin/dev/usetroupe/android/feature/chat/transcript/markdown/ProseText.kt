package dev.usetroupe.android.feature.chat.transcript.markdown

import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.foundation.text.appendInlineContent
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameMillis
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.LinkInteractionListener
import androidx.compose.ui.text.Placeholder
import androidx.compose.ui.text.PlaceholderVerticalAlign
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.withStyle
import dev.usetroupe.android.core.design.PaperMonoFamily
import dev.usetroupe.android.core.design.TroupeColors
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii

/** Inline content ids used inside prose strings. */
internal const val INLINE_GLOBE = "md-globe"
internal const val INLINE_TASK_OPEN = "md-task-open"
internal const val INLINE_TASK_DONE = "md-task-done"

/** The caret Streamdown appends to the last block while streaming (`caret="block"`). */
internal const val BLOCK_CARET = " ▋"

/**
 * Narrow no-break spaces around inline code give its fill the 0.3em side padding
 * (`index.css:2172-2179`) and never wrap away from the code.
 */
private const val CODE_PAD = "\u202F"

/** The thin gap after a URL chip's globe, as a narrow no-break space so the two never part. */
private const val GLOBE_JOIN = "\u202F"

/** A built prose string plus the ranges whose rounded fill is drawn behind the text. */
@Immutable
internal class ProseString(val text: AnnotatedString, val codeRanges: List<IntRange>)

/**
 * Builds the inline run of a block. Links, chips and file paths are [LinkAnnotation]s, so the
 * text stays one paragraph (selection and TalkBack read it as one) and taps hit the exact word.
 */
internal fun buildProse(
    inlines: List<MdInline>,
    colors: TroupeColors,
    actions: MarkdownActions,
    prefix: AnnotatedString? = null,
): ProseString {
    val codeRanges = ArrayList<IntRange>()
    val builder = AnnotatedString.Builder()
    if (prefix != null) builder.append(prefix)
    val linkStyles = TextLinkStyles(
        style = SpanStyle(color = colors.primary, fontWeight = FontWeight.Medium, textDecoration = TextDecoration.Underline),
    )
    fun click(tag: String, onClick: () -> Unit) = LinkAnnotation.Clickable(
        tag = tag,
        styles = linkStyles,
        linkInteractionListener = LinkInteractionListener { onClick() },
    )

    fun appendNodes(nodes: List<MdInline>) {
        for (node in nodes) {
            when (node) {
                is MdText -> builder.append(node.text)
                is MdStrong -> builder.withStyle(SpanStyle(fontWeight = FontWeight.SemiBold)) { appendNodes(node.children) }
                is MdEmphasis -> builder.withStyle(SpanStyle(fontStyle = FontStyle.Italic)) { appendNodes(node.children) }
                is MdStrike -> builder.withStyle(SpanStyle(textDecoration = TextDecoration.LineThrough)) { appendNodes(node.children) }
                is MdCode -> {
                    val start = builder.length
                    builder.withStyle(SpanStyle(fontFamily = PaperMonoFamily, fontSize = 0.88.em)) {
                        append(CODE_PAD)
                        append(node.code)
                        append(CODE_PAD)
                    }
                    codeRanges.add(start until builder.length)
                }
                is MdLink -> {
                    val href = node.href
                    when {
                        node.incomplete || href.isEmpty() -> builder.withStyle(linkStyles.style!!) { appendNodes(node.children) }
                        href.startsWith("#") -> builder.withStyle(linkStyles.style!!) { appendNodes(node.children) }
                        else -> builder.withLink(click(href) { actions.onExternalLink(href) }) { appendNodes(node.children) }
                    }
                }
                is MdUrlChip -> {
                    // The full URL wraps with the prose; the no-break join keeps the globe on its first line.
                    builder.appendInlineContent(INLINE_GLOBE, "🌐")
                    builder.append(GLOBE_JOIN)
                    builder.withLink(click(node.url) { actions.onExternalLink(node.url) }) {
                        append(node.url)
                    }
                }
                is MdFilePath -> builder.withLink(click("file:" + node.path) { actions.onFilePath(node.path, node.line) }) {
                    append(node.label)
                }
                is MdImage -> builder.withStyle(SpanStyle(color = colors.mutedForeground)) {
                    append(node.alt.ifEmpty { "image" })
                }
                MdHardBreak -> builder.append('\n')
            }
        }
    }
    appendNodes(inlines)
    return ProseString(builder.toAnnotatedString(), codeRanges)
}

/**
 * One prose paragraph: inline code fills behind the text, the streaming word fade and the block
 * caret. [animate] fades words that arrive after the first composition while it is true.
 */
@Composable
internal fun ProseText(
    prose: ProseString,
    style: TextStyle,
    color: Color,
    colors: TroupeColors,
    modifier: Modifier = Modifier,
    caret: Boolean = false,
    animate: Boolean = false,
    softWrap: Boolean = true,
) {
    val base = prose.text
    val shown = remember(base, caret) {
        if (!caret) base else AnnotatedString.Builder(base).apply { append(BLOCK_CARET) }.toAnnotatedString()
    }
    val fade = remember { FadeHolder() }
    var frame by remember { mutableLongStateOf(0L) }
    remember(base.text, animate) {
        fade.update(base.text, animate, System.nanoTime() / 1_000_000L)
        0
    }
    val words = fade.words
    if (words.isNotEmpty()) {
        LaunchedEffect(words) {
            while (true) {
                val now = withFrameMillis { System.nanoTime() / 1_000_000L }
                frame = now
                if (WordFade.finished(words, now)) {
                    fade.words = emptyList()
                    break
                }
            }
        }
    }
    var layout by remember { mutableStateOf<TextLayoutResult?>(null) }
    // One map per theme, not per recomposition: a new map makes BasicText update its node.
    val inlineContent = remember(colors) { proseInlineContent(colors) }
    val codeFill = colors.muted.copy(alpha = 0.55f)
    val fading = words.isNotEmpty()
    BasicText(
        text = shown,
        style = style.copy(color = color),
        softWrap = softWrap,
        overflow = TextOverflow.Clip,
        inlineContent = inlineContent,
        onTextLayout = { layout = it },
        modifier = modifier
            .then(if (fading) Modifier.graphicsLayer(compositingStrategy = CompositingStrategy.Offscreen) else Modifier)
            .drawWithContent {
                val l = layout
                if (l != null && prose.codeRanges.isNotEmpty()) {
                    val halfHeight = (style.fontSize.toPx() * 0.6f).coerceAtLeast(6.dp.toPx())
                    for (range in prose.codeRanges) {
                        forEachLineBox(l, range.first, range.last + 1) { left, top, right, bottom ->
                            val mid = (top + bottom) / 2f
                            drawRoundRect(
                                color = codeFill,
                                topLeft = Offset(left, mid - halfHeight),
                                size = Size(right - left, halfHeight * 2f),
                                cornerRadius = CornerRadius(TroupeRadii.Sm.toPx()),
                            )
                        }
                    }
                }
                drawContent()
                if (l != null && fading) eraseUnfaded(l, words, frame)
            },
    )
}

/** The arrival bookkeeping of one paragraph. Not state: [words] is read once per frame anyway. */
private class FadeHolder {
    var previous: String? = null
    var words: List<WordFade.Word> by mutableStateOf(emptyList())

    fun update(text: String, animate: Boolean, nowMs: Long) {
        val prev = previous
        previous = text
        if (!animate || prev == null) {
            if (!animate) words = emptyList()
            return
        }
        val settled = WordFade.settledLength(prev, text)
        if (settled >= text.length) return
        val kept = words.filter { it.end <= settled }
        words = kept + WordFade.schedule(text, settled, nowMs)
    }
}

/** Fades by erasing: each unfinished word's boxes are cut back with DstOut at `1 - alpha`. */
private fun DrawScope.eraseUnfaded(layout: TextLayoutResult, words: List<WordFade.Word>, now: Long) {
    val length = layout.layoutInput.text.length
    for (word in words) {
        val alpha = WordFade.alpha(word, now)
        if (alpha >= 1f) continue
        val end = minOf(word.end, length)
        if (word.start >= end) continue
        forEachLineBox(layout, word.start, end) { left, top, right, bottom ->
            drawRect(
                color = Color.Black,
                topLeft = Offset(left, top),
                size = Size(right - left, bottom - top),
                alpha = 1f - alpha,
                blendMode = BlendMode.DstOut,
            )
        }
    }
}

/** Calls [box] with the rectangle of `[start, end)` on each line it covers. */
internal inline fun forEachLineBox(
    layout: TextLayoutResult,
    start: Int,
    end: Int,
    box: (left: Float, top: Float, right: Float, bottom: Float) -> Unit,
) {
    val length = layout.layoutInput.text.length
    if (start >= end || start >= length) return
    val last = minOf(end, length)
    val firstLine = layout.getLineForOffset(start)
    val lastLine = layout.getLineForOffset(last - 1)
    for (line in firstLine..lastLine) {
        val left = if (line == firstLine) layout.getHorizontalPosition(start, true) else layout.getLineLeft(line)
        val right = if (line == lastLine) layout.getHorizontalPosition(last, true) else layout.getLineRight(line)
        val l = minOf(left, right)
        val r = maxOf(left, right)
        if (r > l) box(l, layout.getLineTop(line), r, layout.getLineBottom(line))
    }
}

/** The globe of a bare-URL chip and the task-list checkboxes. */
private fun proseInlineContent(colors: TroupeColors): Map<String, InlineTextContent> = mapOf(
    INLINE_GLOBE to InlineTextContent(Placeholder(12.sp, 12.sp, PlaceholderVerticalAlign.TextCenter)) {
        Icon(TroupeIcons.Globe, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.fillMaxSize())
    },
    INLINE_TASK_OPEN to InlineTextContent(Placeholder(13.sp, 13.sp, PlaceholderVerticalAlign.TextCenter)) {
        TaskBox(checked = false, colors = colors)
    },
    INLINE_TASK_DONE to InlineTextContent(Placeholder(13.sp, 13.sp, PlaceholderVerticalAlign.TextCenter)) {
        TaskBox(checked = true, colors = colors)
    },
)

/** A disabled GFM checkbox (the browser default, see spec Gaps): a 13px box, ticked when done. */
@Composable
private fun TaskBox(checked: Boolean, colors: TroupeColors) {
    Box(
        Modifier
            .fillMaxSize()
            .border(1.dp, colors.mutedForeground.copy(alpha = 0.6f), TroupeRadii.SmShape),
        contentAlignment = Alignment.Center,
    ) {
        if (checked) {
            Icon(TroupeIcons.Check, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.fillMaxSize())
        }
    }
}
