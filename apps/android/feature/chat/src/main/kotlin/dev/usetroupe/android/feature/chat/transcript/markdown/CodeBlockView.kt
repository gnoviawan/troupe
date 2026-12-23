package dev.usetroupe.android.feature.chat.transcript.markdown

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.sp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.ContentMemo
import dev.usetroupe.android.feature.chat.transcript.highlight.SyntaxHighlighter
import dev.usetroupe.android.feature.chat.transcript.highlight.SyntaxPalette
import dev.usetroupe.android.feature.chat.transcript.highlight.highlightedCode

/** An unclosed fence past this many chars renders plain until it closes (`chat-markdown-code.tsx:41`). */
internal const val STREAMING_HIGHLIGHT_LIMIT = 3000

/** The fence's label: the language lowercased, or `text` (`chat-markdown-code.tsx:186`). */
internal fun codeLanguageLabel(language: String?): String = language?.lowercase()?.ifBlank { null } ?: "text"

/** The Download file name: `file.<language>`, or `file.txt` for none or `text` (`:118-119`). */
internal fun codeFileName(language: String?): String {
    val label = codeLanguageLabel(language)
    return if (label == "text") "file.txt" else "file.$label"
}

private data class HighlightKey(val code: String, val language: String?, val palette: SyntaxPalette, val highlight: Boolean)

/** Highlighted closed code blocks by content (see [MarkdownMemo] for why `remember` is not enough). */
internal object HighlightMemo {
    val code = ContentMemo<Any, AnnotatedString>(64)
}

/** Whether to colour a block now: never for plain, and not for a long fence still streaming. */
internal fun shouldHighlight(block: MdCodeBlock): Boolean =
    !SyntaxHighlighter.isPlain(block.language) && (block.closed || block.code.length <= STREAMING_HIGHLIGHT_LIMIT)

/** The header label: the file the fence names, else its language (v2 E1 `.cb .h`). */
internal fun codeHeaderLabel(block: MdCodeBlock): String = block.title ?: codeLanguageLabel(block.language)

/**
 * A fenced code block per v2 E1 (`.cb`): one card, 12dp radius, the card surface; a 40dp header
 * (12dp in, 4dp at the end) with the file name or language in 13sp mono muted and a 36dp Copy
 * whose glyph swaps to a check (no toast); then the code in mono 13/20, 12dp sides and bottom,
 * never wrapping, scrolling sideways and capped at 400dp tall. Copy is off while the reply streams.
 */
@Composable
internal fun CodeBlockView(block: MdCodeBlock, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val actions = LocalMarkdownActions.current
    val streaming = LocalProseStreaming.current
    val palette = if (colors.isDark) SyntaxPalette.Dark else SyntaxPalette.Light
    val highlight = shouldHighlight(block)
    val code = remember(block.code, block.language, palette, highlight) {
        val source = block.code.trimEnd('\n')
        // A closed fence never changes again: highlight it once per content, not once per composition.
        if (block.closed) {
            HighlightMemo.code.getOrPut(HighlightKey(source, block.language, palette, highlight)) {
                highlightedCode(source, block.language, palette, highlight)
            }
        } else {
            highlightedCode(source, block.language, palette, highlight)
        }
    }
    val label = codeHeaderLabel(block)
    Column(
        modifier
            .fillMaxWidth()
            .cardSurface(TroupeRadii.XlShape)
            .clip(TroupeRadii.XlShape),
    ) {
        Row(
            Modifier.fillMaxWidth().height(40.dp).padding(start = 12.dp, end = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                label,
                style = TroupeTheme.typography.code.copy(fontSize = 13.sp, lineHeight = 20.sp),
                color = colors.mutedForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            actions.onDownload?.let { download ->
                IconAction(
                    icon = TroupeIcons.Download,
                    label = "Download",
                    enabled = !streaming,
                    onClick = { download(block.title ?: codeFileName(block.language), block.code) },
                    size = 36.dp,
                    glyph = 16.dp,
                )
            }
            CopyAction(enabled = !streaming, onCopy = { actions.onCopy(block.code) }, size = 36.dp, glyph = 16.dp, label = "Copy code")
        }
        Box(
            Modifier
                .fillMaxWidth()
                .heightIn(max = 400.dp)
                .verticalScroll(rememberScrollState())
                .horizontalScroll(rememberScrollState())
                .semantics { contentDescription = "$label code" }
                .padding(start = 12.dp, end = 12.dp, bottom = 12.dp),
        ) {
            Text(
                code,
                style = TroupeTheme.typography.code.copy(fontSize = 13.sp, lineHeight = 20.sp),
                color = palette.plain,
                softWrap = false,
            )
        }
    }
}
