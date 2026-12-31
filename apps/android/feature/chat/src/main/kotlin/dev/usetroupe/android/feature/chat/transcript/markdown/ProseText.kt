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
import androidx.compose.runtime.mutableIntStateOf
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
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.PaperMonoFamily
import dev.usetroupe.android.core.design.TroupeColors
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.model.platform.uptimeMillis

/** Inline content ids used inside prose strings. */
internal const val INLINE_GLOBE = "md-globe"
internal const val INLINE_TASK_OPEN = "md-task-open"
internal const val INLINE_TASK_DONE = "md-task-done"
internal const val INLINE_FILE = "md-file"
internal const val INLINE_SKILL = "md-skill"

/** The caret Streamdown appends to the last block while streaming (`caret="block"`). */
internal const val BLOCK_CARET = " ▋"

/**
 * Narrow no-break spaces around inline code give its fill the 0.3em side padding
 * (`index.css:2172-2179`) and never wrap away from the code.
 */
private const val CODE_PAD = "\u202F"

/** A mention chip's side padding and icon gap, no-break so a chip never splits across lines. */
private const val CHIP_PAD = "\u202F"

/** The thin gap after a URL chip's globe, as a narrow no-break space so the two never part. */
private const val GLOBE_JOIN = "\u202F"

/**
 * A built prose string plus the ranges whose rounded fill is drawn behind the text: inline code
 * (v2 `.ar code`) and the taller mention chips (v2 `.mchip`).
 */
@Immutable
internal class ProseString(
    val text: AnnotatedString,
    val codeRanges: List<IntRange>,
    val chipRanges: List<IntRange> = emptyList(),
    /** The formulas in the text, each at the inline content id of its place here ([formulaId]). */
    val formulas: List<Formula> = emptyList(),
)

/** What an inline code span reads as: plain code, a file chip, or a skill chip. */
internal enum class InlineCodeKind { Code, File, Skill }

private val FILE_NAME = Regex("""^[\w@.~/-]*[\w-]\.([A-Za-z][A-Za-z0-9]{0,9})$""")

/** Extensions a code path must end in to read as a file rather than `pkg/obj.field`. */
private val FILE_EXTENSIONS = setOf(
    "c", "cc", "cpp", "cs", "css", "csv", "dart", "env", "gif", "go", "gradle", "h", "hpp", "html", "ini", "java", "jpeg", "jpg",
    "js", "json", "jsonc", "jsx", "kt", "kts", "lock", "lua", "md", "mdx", "mjs", "mp3", "mp4", "pdf", "php", "png", "py", "rb",
    "rs", "scss", "sh", "sql", "svg", "swift", "toml", "ts", "tsv", "tsx", "txt", "vue", "wasm", "webp", "xml", "yaml", "yml", "zig",
)

/**
 * A code span that is a path to a file (`src/styles/login.css`) reads as a file chip labelled with
 * its name; a bare `login.css` stays code (v2 E1), as the web app only links text with a slash
 * (`file-path-links.ts` `looksLikeFilePath`). One followed by " skill"
 * (`` the `frontend-design` skill ``) reads as a skill chip. Anything else stays code.
 */
internal fun inlineCodeKind(code: String, following: String?): InlineCodeKind {
    if (following != null && SKILL_FOLLOW.containsMatchIn(following) && SKILL_NAME.matches(code)) return InlineCodeKind.Skill
    if ('/' !in code || "://" in code) return InlineCodeKind.Code
    val ext = FILE_NAME.matchEntire(code)?.groupValues?.get(1)?.lowercase() ?: return InlineCodeKind.Code
    return if (ext in FILE_EXTENSIONS) InlineCodeKind.File else InlineCodeKind.Code
}

/** A file chip's label: the path's last segment. */
internal fun chipFileName(path: String): String = path.trimEnd('/').substringAfterLast('/')

private val SKILL_FOLLOW = Regex("^\\s+skills?\\b", RegexOption.IGNORE_CASE)
private val SKILL_NAME = Regex("^[a-z0-9][a-z0-9:_-]*$")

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
    val chipRanges = ArrayList<IntRange>()
    val formulas = ArrayList<Formula>()
    val builder = AnnotatedString.Builder()
    if (prefix != null) builder.append(prefix)
    // v2 `.ar a`: primary, no underline. A file path is `.flink`: foreground, underlined.
    val linkStyles = TextLinkStyles(style = SpanStyle(color = colors.primary))
    val fileLinkStyles = TextLinkStyles(style = SpanStyle(color = colors.foreground, textDecoration = TextDecoration.Underline))
    val plainStyles = TextLinkStyles(style = SpanStyle())
    fun click(tag: String, plain: Boolean = false, onClick: () -> Unit) = LinkAnnotation.Clickable(
        tag = tag,
        styles = if (plain) plainStyles else linkStyles,
        linkInteractionListener = LinkInteractionListener { onClick() },
    )
    fun appendCode(code: String) {
        val start = builder.length
        builder.withStyle(SpanStyle(fontFamily = PaperMonoFamily, fontSize = 13.sp)) {
            append(CODE_PAD)
            append(code)
            append(CODE_PAD)
        }
        codeRanges.add(start until builder.length)
    }

    fun appendChip(icon: String, label: String, onClick: (() -> Unit)?) {
        val start = builder.length
        builder.withStyle(SpanStyle(fontSize = 14.sp, color = colors.foreground)) {
            append(CHIP_PAD)
            appendInlineContent(icon, "\u25A1")
            append(CHIP_PAD)
            if (onClick != null) withLink(click("chip:$label", plain = true, onClick)) { append(label) } else append(label)
            append(CHIP_PAD)
        }
        chipRanges.add(start until builder.length)
    }

    fun appendNodes(nodes: List<MdInline>) {
        for ((index, node) in nodes.withIndex()) {
            when (node) {
                is MdText -> builder.append(node.text)
                is MdStrong -> builder.withStyle(SpanStyle(fontWeight = FontWeight.SemiBold)) { appendNodes(node.children) }
                is MdEmphasis -> builder.withStyle(SpanStyle(fontStyle = FontStyle.Italic)) { appendNodes(node.children) }
                is MdStrike -> builder.withStyle(SpanStyle(textDecoration = TextDecoration.LineThrough)) { appendNodes(node.children) }
                is MdCode -> when (inlineCodeKind(node.code, (nodes.getOrNull(index + 1) as? MdText)?.text)) {
                    InlineCodeKind.File -> appendChip(INLINE_FILE, chipFileName(node.code)) { actions.onFilePath(node.code, null) }
                    InlineCodeKind.Skill -> appendChip(INLINE_SKILL, node.code, onClick = null)
                    InlineCodeKind.Code -> appendCode(node.code)
                }
                is MdMath -> {
                    val formula = Formulas.read(node.tex, node.display)
                    if (formula == null) {
                        appendCode(node.tex.trim())
                    } else {
                        builder.appendInlineContent(formulaId(formulas.size), formula.spoken)
                        formulas += formula
                    }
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
                is MdFilePath -> builder.withLink(
                    LinkAnnotation.Clickable("file:" + node.path, fileLinkStyles, LinkInteractionListener { actions.onFilePath(node.path, node.line) }),
                ) {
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
    return ProseString(builder.toAnnotatedString(), codeRanges, chipRanges, formulas)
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
        fade.update(base.text, animate, uptimeMillis())
        0
    }
    val words = fade.words
    if (words.isNotEmpty()) {
        LaunchedEffect(words) {
            while (true) {
                val now = withFrameMillis { uptimeMillis() }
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
    val room = remember { mutableIntStateOf(Int.MAX_VALUE) }
    val formulas = if (prose.formulas.isEmpty()) emptyMap() else formulaContent(prose.formulas, style, color, room.intValue)
    val codeFill = colors.muted
    val fading = words.isNotEmpty()
    BasicText(
        text = shown,
        style = if (formulas.isEmpty()) style.copy(color = color) else style.copy(color = color).growingLines(),
        softWrap = softWrap,
        overflow = TextOverflow.Clip,
        inlineContent = if (formulas.isEmpty()) inlineContent else inlineContent + formulas,
        onTextLayout = { layout = it },
        modifier = modifier
            .then(if (formulas.isEmpty()) Modifier else Modifier.reportsRoom(room))
            .then(if (fading) Modifier.graphicsLayer(compositingStrategy = CompositingStrategy.Offscreen) else Modifier)
            .drawWithContent {
                val l = layout
                if (l != null) {
                    // v2: code is 13px with 1px vertical padding (a 22px well); a chip is 24px tall.
                    fillRanges(l, prose.codeRanges, codeFill, halfHeight = 11.dp.toPx(), radius = 5.dp.toPx())
                    fillRanges(l, prose.chipRanges, codeFill, halfHeight = 12.dp.toPx(), radius = 7.dp.toPx())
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

private fun DrawScope.fillRanges(layout: TextLayoutResult, ranges: List<IntRange>, color: Color, halfHeight: Float, radius: Float) {
    for (range in ranges) {
        forEachLineBox(layout, range.first, range.last + 1) { left, top, right, bottom ->
            val mid = (top + bottom) / 2f
            drawRoundRect(
                color = color,
                topLeft = Offset(left, mid - halfHeight),
                size = Size(right - left, halfHeight * 2f),
                cornerRadius = CornerRadius(radius),
            )
        }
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
    INLINE_FILE to InlineTextContent(Placeholder(13.sp, 13.sp, PlaceholderVerticalAlign.TextCenter)) {
        Icon(TroupeIcons.FileCode, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.fillMaxSize())
    },
    INLINE_SKILL to InlineTextContent(Placeholder(13.sp, 13.sp, PlaceholderVerticalAlign.TextCenter)) {
        Icon(TroupeIcons.Sparkles, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.fillMaxSize())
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
