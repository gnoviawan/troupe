package dev.usetroupe.android.feature.chat.files

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.transcript.highlight.SyntaxHighlighter
import dev.usetroupe.android.feature.chat.transcript.highlight.SyntaxPalette
import dev.usetroupe.android.feature.chat.transcript.highlight.SyntaxSpan
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** Files up to this size are highlighted while composing; bigger ones off the main thread. */
private const val SYNC_HIGHLIGHT_CHARS = 64_000

/** No-wrap rows are as wide as the longest line, up to this many columns. */
private const val MAX_NO_WRAP_COLUMNS = 4_000

private const val TAB_COLUMNS = 4

/** The viewer and editor code face: 13/20 mono with ligatures off, so `=>` and `!=` read as typed. */
@Composable
internal fun fileCodeStyle(): TextStyle =
    TroupeTheme.typography.code.copy(fontSize = 13.sp, lineHeight = 20.sp, fontFeatureSettings = "liga 0, calt 0")

/** Line numbers: 11sp on the code's 20sp line, so a number sits on its line at every font scale. */
@Composable
internal fun fileGutterStyle(): TextStyle = fileCodeStyle().copy(fontSize = 11.sp)

/** The gutter fits the widest line number, and grows with the font scale. */
internal fun fileGutterWidth(lineCount: Int, density: Density): Dp {
    val digits = maxOf(2, lineCount.toString().length)
    return with(density) { (digits * 7).sp.toDp() } + 12.dp
}

/** A text file split into lines once, with each line's offset in the full text for the highlighter's spans. */
@Immutable
internal class CodeLines(val text: String, val lines: List<String>, val starts: IntArray)

/** Splits on `\n`, drops a `\r` before it, and shows no empty line after a final newline. */
internal fun splitCodeLines(text: String): CodeLines {
    val lines = ArrayList<String>()
    val starts = ArrayList<Int>()
    var start = 0
    for (i in text.indices) {
        if (text[i] != '\n') continue
        val end = if (i > start && text[i - 1] == '\r') i - 1 else i
        starts.add(start)
        lines.add(text.substring(start, end))
        start = i + 1
    }
    if (start < text.length || lines.isEmpty()) {
        starts.add(start)
        lines.add(text.substring(start).removeSuffix("\r"))
    }
    return CodeLines(text, lines, starts.toIntArray())
}

/** Cuts whole-file spans into per-line spans with line-relative offsets; a block comment spans its lines. */
internal fun spansByLine(spans: List<SyntaxSpan>, code: CodeLines): List<List<SyntaxSpan>> {
    val n = code.lines.size
    val out = arrayOfNulls<ArrayList<SyntaxSpan>>(n)
    var line = 0
    for (span in spans) {
        var start = span.start
        while (true) {
            while (line + 1 < n && code.starts[line + 1] <= start) line++
            val lineStart = code.starts[line]
            val lineEnd = lineStart + code.lines[line].length
            val end = minOf(span.end, lineEnd)
            if (end > start) {
                val list = out[line] ?: ArrayList<SyntaxSpan>().also { out[line] = it }
                list.add(SyntaxSpan(start - lineStart, end - lineStart, span.role))
            }
            if (span.end <= lineEnd || line + 1 >= n) break
            start = code.starts[line + 1]
        }
    }
    return out.map { it ?: emptyList() }
}

/** Per-line spans, or null while a big file is still being highlighted (it shows plain meanwhile). */
@Composable
private fun rememberLineSpans(code: CodeLines, language: String?): List<List<SyntaxSpan>>? {
    if (SyntaxHighlighter.isPlain(language)) return null
    if (code.text.length <= SYNC_HIGHLIGHT_CHARS) {
        return remember(code, language) { spansByLine(SyntaxHighlighter.highlight(code.text, language), code) }
    }
    val spans by produceState<List<List<SyntaxSpan>>?>(null, code, language) {
        value = withContext(Dispatchers.Default) { spansByLine(SyntaxHighlighter.highlight(code.text, language), code) }
    }
    return spans
}

/**
 * One line with its tabs expanded to [TAB_COLUMNS] (Android draws a tab a few pixels wide) and
 * its spans moved to match.
 */
private fun styledLine(line: String, spans: List<SyntaxSpan>?, palette: SyntaxPalette): AnnotatedString {
    val display: String
    val map: IntArray?
    if (line.indexOf('\t') < 0) {
        display = line
        map = null
    } else {
        val sb = StringBuilder(line.length + 8)
        map = IntArray(line.length + 1)
        for (i in line.indices) {
            map[i] = sb.length
            if (line[i] == '\t') {
                do {
                    sb.append(' ')
                } while (sb.length % TAB_COLUMNS != 0)
            } else {
                sb.append(line[i])
            }
        }
        map[line.length] = sb.length
        display = sb.toString()
    }
    if (spans.isNullOrEmpty()) return AnnotatedString(display)
    val builder = AnnotatedString.Builder(display)
    for (span in spans) {
        val style = palette.style(span.role) ?: continue
        val s = span.start.coerceAtMost(line.length)
        val e = span.end.coerceAtMost(line.length)
        if (e <= s) continue
        builder.addStyle(style, map?.get(s) ?: s, map?.get(e) ?: e)
    }
    return builder.toAnnotatedString()
}

private fun displayColumns(line: String): Int {
    var col = 0
    for (c in line) col = if (c == '\t') (col / TAB_COLUMNS + 1) * TAB_COLUMNS else col + 1
    return col
}

/**
 * The read-only code viewer (mockup `f-viewer`): 13sp mono, a line-number gutter, one lazy row per
 * line so a 1 MiB file composes only what is on screen. With [wrap] a long line wraps and its
 * continuation rows show `↳` instead of a number; without it every row scrolls sideways together
 * while the gutter stays put. [focusLine] (1-based) scrolls to that line and shades it.
 */
@Composable
internal fun FileCodeView(
    text: String,
    language: String?,
    wrap: Boolean,
    focusLine: Int?,
    modifier: Modifier = Modifier,
) {
    val colors = TroupeTheme.colors
    val palette = if (colors.isDark) SyntaxPalette.Dark else SyntaxPalette.Light
    val code = remember(text) { splitCodeLines(text) }
    val spans = rememberLineSpans(code, language)
    val style = fileCodeStyle().copy(color = palette.plain)
    val gutterStyle = fileGutterStyle().copy(color = colors.mutedForeground.copy(alpha = 0.75f))
    val gutterWidth = fileGutterWidth(code.lines.size, LocalDensity.current)
    val listState = rememberLazyListState()
    val hScroll = rememberScrollState()
    val rowWidth = if (wrap) null else rememberNoWrapWidth(code, style)

    LaunchedEffect(code, focusLine) {
        if (focusLine != null) listState.scrollToItem((focusLine - 3).coerceIn(0, code.lines.lastIndex))
    }
    LazyColumn(
        state = listState,
        modifier = modifier.fillMaxSize().testTag("file-code"),
        contentPadding = PaddingValues(top = 6.dp, bottom = 8.dp),
    ) {
        items(count = code.lines.size, key = { it }) { index ->
            CodeRow(
                number = index + 1,
                styled = remember(code, index, spans, palette) { styledLine(code.lines[index], spans?.get(index), palette) },
                style = style,
                gutterStyle = gutterStyle,
                gutterWidth = gutterWidth,
                shade = if (focusLine == index + 1) colors.foreground.copy(alpha = 0.05f) else Color.Transparent,
                rowWidth = rowWidth,
                hScroll = hScroll,
            )
        }
    }
}

@Composable
private fun CodeRow(
    number: Int,
    styled: AnnotatedString,
    style: TextStyle,
    gutterStyle: TextStyle,
    gutterWidth: Dp,
    shade: Color,
    rowWidth: Dp?,
    hScroll: ScrollState,
) {
    var rows by remember { mutableIntStateOf(1) }
    Row(
        Modifier
            .fillMaxWidth()
            .background(shade)
            .semantics(mergeDescendants = true) {},
    ) {
        Text(
            text = if (rowWidth == null && rows > 1) "$number" + "\n↳".repeat(rows - 1) else "$number",
            style = gutterStyle,
            textAlign = TextAlign.End,
            modifier = Modifier
                .width(gutterWidth)
                .padding(end = 12.dp)
                .clearAndSetSemantics { contentDescription = "Line $number" },
        )
        if (rowWidth == null) {
            Text(
                text = styled,
                style = style,
                onTextLayout = { if (it.lineCount != rows) rows = it.lineCount },
                modifier = Modifier.weight(1f).padding(end = 10.dp),
            )
        } else {
            // Every row is the same width, so one shared ScrollState moves them all and keeps one range.
            Box(Modifier.weight(1f).horizontalScroll(hScroll)) {
                Text(
                    text = styled,
                    style = style,
                    softWrap = false,
                    maxLines = 1,
                    modifier = Modifier.width(rowWidth).padding(end = 10.dp),
                )
            }
        }
    }
}

/** The width of the longest line in this face, measured once per file. */
@Composable
private fun rememberNoWrapWidth(code: CodeLines, style: TextStyle): Dp {
    val measurer = rememberTextMeasurer()
    val density = LocalDensity.current
    return remember(code, style, density) {
        val sample = "0".repeat(16)
        val advance = measurer.measure(text = sample, style = style).size.width / 16f
        val columns = minOf(code.lines.maxOf { displayColumns(it) }, MAX_NO_WRAP_COLUMNS) + 2
        with(density) { (advance * columns).toDp() } + 10.dp
    }
}
