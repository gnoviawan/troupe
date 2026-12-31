package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.transcript.markdown.LocalMarkdownActions
import dev.usetroupe.android.feature.chat.transcript.markdown.LocalProseColor
import dev.usetroupe.android.feature.chat.transcript.markdown.LocalProseStreaming
import dev.usetroupe.android.feature.chat.transcript.markdown.MarkdownBlocks
import dev.usetroupe.android.feature.chat.transcript.markdown.MarkdownOptions
import dev.usetroupe.android.feature.chat.transcript.markdown.MdBlock
import dev.usetroupe.android.feature.chat.transcript.markdown.MdParagraph
import dev.usetroupe.android.feature.chat.transcript.markdown.ProseText
import dev.usetroupe.android.feature.chat.transcript.markdown.buildProse
import dev.usetroupe.android.feature.chat.transcript.markdown.parseMarkdown
import dev.usetroupe.android.feature.chat.transcript.markdown.settledMarkdown

/** The colours of text here: [fore], [quiet] for what steps back, and the [ground] behind them. */
@Immutable
internal data class CardInk(val fore: Color, val quiet: Color, val ground: Color)

private val LocalCardInk = compositionLocalOf<CardInk?> { null }

private val LocalCardAlign = compositionLocalOf { TextAlign.Unspecified }

@Composable
internal fun cardInk(): CardInk {
    val colors = TroupeTheme.colors
    return LocalCardInk.current ?: CardInk(colors.foreground, colors.mutedForeground, colors.terminalBg)
}

/** Draws [content], Markdown in it too, with the text colours of a coloured box. */
@Composable
internal fun WithCardInk(ink: CardInk, content: @Composable () -> Unit) {
    CompositionLocalProvider(LocalCardInk provides ink, LocalProseColor provides ink.fore, content = content)
}

/** Draws [content] with its lines of words centred when the column around it is. */
@Composable
internal fun Aligned(align: String, content: @Composable () -> Unit) {
    val lines = when (align) {
        "center" -> TextAlign.Center
        "end" -> TextAlign.End
        else -> TextAlign.Unspecified
    }
    CompositionLocalProvider(LocalCardAlign provides lines, content = content)
}

/** The colour a program names for words, moved in lightness where it would not read, or [default]. */
@Composable
internal fun wordsInk(name: String, default: Color = cardInk().fore): Color {
    if (name.isEmpty()) return default
    val colors = TroupeTheme.colors
    val ground = cardInk().ground
    return remember(name, colors, ground) { cardColor(colors, name)?.readableOn(ground) } ?: default
}

@Composable
internal fun CardWords(
    text: String,
    style: TextStyle = TroupeTheme.typography.body,
    color: Color = cardInk().fore,
    modifier: Modifier = Modifier,
    maxLines: Int = Int.MAX_VALUE,
) {
    Text(
        text,
        style = style,
        color = color,
        textAlign = LocalCardAlign.current.takeUnless { it == TextAlign.Unspecified },
        maxLines = maxLines,
        overflow = TextOverflow.Ellipsis,
        modifier = modifier,
    )
}

/** Words that may hold inline Markdown: bold, code and links draw as they do in the reply around the card, and formulas do too. */
@Composable
internal fun CardProse(text: String, style: TextStyle, color: Color, modifier: Modifier = Modifier) {
    if (text.none { it in "*`[$\\" }) {
        CardWords(text, style, color, modifier)
        return
    }
    val blocks = rememberMarkdown(text)
    if (!blocks.all { it is MdParagraph }) {
        CompositionLocalProvider(LocalProseColor provides color) { MarkdownBlocks(blocks, caret = false, animate = false, modifier = modifier) }
        return
    }
    val colors = TroupeTheme.colors
    val actions = LocalMarkdownActions.current
    val aligned = style.copy(textAlign = LocalCardAlign.current)
    Column(modifier, verticalArrangement = Arrangement.spacedBy(4.dp)) {
        blocks.forEachIndexed { n, block ->
            key(n) {
                val prose = remember(block, colors, actions) { buildProse((block as MdParagraph).inlines, colors, actions) }
                ProseText(prose, aligned, color, colors)
            }
        }
    }
}

/** A `Markdown` component's text, as the reply's own. */
@Composable
internal fun CardMarkdown(text: String, modifier: Modifier = Modifier) {
    MarkdownBlocks(rememberMarkdown(text), caret = false, animate = false, modifier = modifier)
}

@Composable
private fun rememberMarkdown(text: String): List<MdBlock> {
    val streaming = LocalProseStreaming.current
    return remember(text, streaming) {
        val parse = { parseMarkdown(text, streaming, MarkdownOptions(filePathLinks = false, math = true)) }
        if (streaming) parse() else settledMarkdown(text, filePathLinks = false, math = true, parse)
    }
}

/** Stands in for a component this app draws nothing for. */
@Composable
internal fun CannotDraw(name: String) {
    CardWords("$name cannot be drawn here yet.", TroupeTheme.typography.caption, cardInk().quiet)
}
