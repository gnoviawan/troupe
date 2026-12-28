package dev.usetroupe.android.core.design

import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.max
import kotlin.math.ceil

// Heights of parts that are not drawn yet, for a sheet that decides once how tall it is.

/** One line of [style], at the text size of the phone. */
@Composable
fun lineHeightOf(style: TextStyle): Dp = with(LocalDensity.current) { whole(style.lineHeight.toDp()) }

/** A `SheetRow` with a line under its name. */
@Composable
fun twoLineRowHeight(): Dp {
    val type = TroupeTheme.typography
    val words = lineHeightOf(type.listTitle) + lineHeightOf(type.listSecond)
    return with(LocalDensity.current) { max(whole(TroupeLayout.SheetRow), words + whole(6.dp) * 2) }
}

/** A [Segment] with one line in each option. */
@Composable
fun segmentHeight(): Dp {
    val words = lineHeightOf(TroupeTheme.typography.control)
    return with(LocalDensity.current) { max(whole(38.dp), words + whole(9.dp) * 2) + whole(3.dp) * 2 }
}

/** Up to the next whole pixel: a sum of these is never less than the parts take. */
private fun Density.whole(height: Dp): Dp = ceil(height.toPx()).toDp()
