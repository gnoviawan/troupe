package dev.usetroupe.android.core.design

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

/** The room round the words of a [RaisedCard] that holds no rows. A [ButtonRow] in it starts 6dp further out. */
val RaisedCardPadding = PaddingValues(start = TroupeLayout.RaisedInset, top = 13.dp, end = TroupeLayout.RaisedEnd, bottom = 12.dp)

/**
 * The one raised thing of a page: `popover` with the dock's hairline and shadow, 8dp from the sides.
 *
 * Without [padding] the content has the full width, so a [ListRow] in it keeps its mark in the gutter
 * and its fill to the edge; the text edge inside is 20dp ([LocalTextEdge]), which is the page's 28dp,
 * and a row ends 14dp from the side ([LocalRowEnd]). For words and buttons pass [RaisedCardPadding].
 * The composer uses [TroupeRadii.DockShape].
 *
 * @param animateHeight the card follows its content when that gets taller or shorter. Do not put
 *   [cardHeight] on [modifier]: out there it cuts off the shadow and the hairline
 */
@Composable
fun RaisedCard(
    modifier: Modifier = Modifier,
    shape: Shape = TroupeRadii.CardShape,
    padding: PaddingValues = PaddingValues(0.dp),
    animateHeight: Boolean = false,
    content: @Composable ColumnScope.() -> Unit,
) {
    val start = padding.calculateStartPadding(LocalLayoutDirection.current)
    CompositionLocalProvider(
        LocalTextEdge provides TroupeLayout.RaisedInset,
        LocalRowEnd provides TroupeLayout.RaisedEnd,
        LocalButtonOutset provides (start - TroupeLayout.RaisedEnd).coerceAtLeast(0.dp),
    ) {
        Column(
            modifier
                .fillMaxWidth()
                .padding(horizontal = TroupeLayout.RaisedMargin)
                .raised(shape)
                .then(if (animateHeight) Modifier.cardHeight() else Modifier)
                .padding(padding),
            content = content,
        )
    }
}

/**
 * The question or title of a card with [RaisedCardPadding], a heading for a screen reader. [mark] hangs
 * left of its first line: `RowMark.Dot(colors.warning, "Needs you")`.
 */
@Composable
fun CardTitle(text: String, modifier: Modifier = Modifier, mark: RowMark? = null) {
    val style = TroupeTheme.typography.cardTitle
    val edge = LocalTextEdge.current
    Box(modifier.fillMaxWidth()) {
        if (mark != null) MarkSlot(mark, edge, style, Modifier.offset(x = -edge))
        Text(text, style = style, color = TroupeTheme.colors.foreground, modifier = Modifier.semantics { heading() })
    }
}

/**
 * True for parts that already stand on a [raised] surface of their owner: a request over the composer
 * shares the composer's, so the two are one thing.
 */
val LocalOnRaised = compositionLocalOf { false }

/** The raised surface itself, for a part that sets its own margins. With [LocalOnRaised] it only clips. */
fun Modifier.raised(shape: Shape = TroupeRadii.CardShape): Modifier = composed {
    val surface = if (LocalOnRaised.current) Modifier else troupeShadow(TroupeTheme.shadows.dock, shape, fill = TroupeTheme.colors.popover)
    surface.clip(shape)
}
