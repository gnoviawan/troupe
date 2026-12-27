package dev.usetroupe.android.core.design

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.unit.dp

/** The room round the words of a [RaisedCard] that holds no rows. */
val RaisedCardPadding = PaddingValues(start = TroupeLayout.RaisedInset, top = 13.dp, end = 14.dp, bottom = 12.dp)

/**
 * The one raised thing of a page: `popover` with the dock's hairline and shadow, 8dp from the sides.
 *
 * Without [padding] the content has the full width, so a [ListRow] in it keeps its mark in the gutter
 * and its fill to the edge; the text edge inside is 20dp ([LocalTextEdge]), which is the page's 28dp.
 * For words and buttons pass [RaisedCardPadding]. The composer uses [TroupeRadii.DockShape].
 */
@Composable
fun RaisedCard(
    modifier: Modifier = Modifier,
    shape: Shape = TroupeRadii.CardShape,
    padding: PaddingValues = PaddingValues(0.dp),
    content: @Composable ColumnScope.() -> Unit,
) {
    CompositionLocalProvider(LocalTextEdge provides TroupeLayout.RaisedInset) {
        Column(modifier.fillMaxWidth().padding(horizontal = TroupeLayout.RaisedMargin).raised(shape).padding(padding), content = content)
    }
}

/** The raised surface itself, for a part that sets its own margins. */
fun Modifier.raised(shape: Shape = TroupeRadii.CardShape): Modifier = composed {
    troupeShadow(TroupeTheme.shadows.dock, shape, fill = TroupeTheme.colors.popover).clip(shape)
}
