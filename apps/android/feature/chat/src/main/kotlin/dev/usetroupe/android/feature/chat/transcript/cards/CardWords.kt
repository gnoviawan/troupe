package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.transcript.markdown.LocalProseColor

/** The colours of text here: [fore], [quiet] for what steps back, and the [ground] behind them. */
@Immutable
internal data class CardInk(val fore: Color, val quiet: Color, val ground: Color)

private val LocalCardInk = compositionLocalOf<CardInk?> { null }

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

@Composable
internal fun CardWords(
    text: String,
    style: TextStyle = TroupeTheme.typography.body,
    color: Color = cardInk().fore,
    modifier: Modifier = Modifier,
) {
    Text(text, style = style, color = color, modifier = modifier)
}

/** Stands in for a component this app draws nothing for. */
@Composable
internal fun CannotDraw(name: String) {
    CardWords("$name cannot be drawn here yet.", TroupeTheme.typography.caption, cardInk().quiet)
}
