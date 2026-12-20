package dev.usetroupe.android.feature.chat.transcript.markdown

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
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

/**
 * A fenced code block (Streamdown `CodeBlock` as `ChatMarkdownCode` configures it):
 * - container: 12dp radius, 1dp `border`, 8dp padding, 8dp gap, on `card` (the PWA classes say
 *   `bg-sidebar`; screenshot 06 renders #0f1011, which is `card`);
 * - header: 32dp, the language in mono, 4dp in, muted;
 * - actions pill 8dp from the top and end: Download then Copy, 24dp slots with 14dp glyphs, both
 *   disabled while the reply streams;
 * - body: 6dp radius, 1dp `border`, `background`, 16dp padding, mono 15/24, never wraps, capped at
 *   400dp and scrolls both ways.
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
    val label = codeLanguageLabel(block.language)
    Box(
        modifier
            .fillMaxWidth()
            .clip(TroupeRadii.XlShape)
            .background(colors.card)
            .border(1.dp, colors.border, TroupeRadii.XlShape)
            .padding(8.dp),
    ) {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(Modifier.fillMaxWidth().height(32.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    label,
                    style = TroupeTheme.typography.code,
                    color = colors.mutedForeground,
                    modifier = Modifier.padding(start = 4.dp),
                )
            }
            Box(
                Modifier
                    .fillMaxWidth()
                    .heightIn(max = 400.dp)
                    .clip(TroupeRadii.MdShape)
                    .background(colors.background)
                    .border(1.dp, colors.border, TroupeRadii.MdShape)
                    .verticalScroll(rememberScrollState())
                    .horizontalScroll(rememberScrollState())
                    .semantics { contentDescription = "$label code" }
                    .padding(16.dp),
            ) {
                Text(
                    code,
                    style = TroupeTheme.typography.code,
                    color = if (colors.isDark) SyntaxPalette.Dark.plain else SyntaxPalette.Light.plain,
                    softWrap = false,
                )
            }
        }
        Row(
            Modifier
                .align(Alignment.TopEnd)
                .clip(TroupeRadii.MdShape)
                .background(colors.sidebarBackground.copy(alpha = 0.8f))
                .border(1.dp, colors.sidebarBackground, TroupeRadii.MdShape)
                .padding(horizontal = 6.dp, vertical = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            actions.onDownload?.let { download ->
                IconAction(
                    icon = TroupeIcons.Download,
                    label = "Download",
                    enabled = !streaming,
                    onClick = { download(codeFileName(block.language), block.code) },
                )
            }
            CopyAction(enabled = !streaming, onCopy = { actions.onCopy(block.code) })
        }
    }
}
