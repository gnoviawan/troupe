package dev.usetroupe.android.core.design

import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/** Tailwind's 4px unit (`p-1` = 4dp). There is no custom spacing scale. */
object TroupeSpacing {
    val Unit: Dp = 4.dp

    /** `p-{n}` in dp, e.g. `step(2.5f)` = 10dp. */
    fun step(n: Float): Dp = (4f * n).dp

    val S0_5: Dp = 2.dp
    val S1: Dp = 4.dp
    val S1_5: Dp = 6.dp
    val S2: Dp = 8.dp
    val S2_5: Dp = 10.dp
    val S3: Dp = 12.dp
    val S3_5: Dp = 14.dp
    val S4: Dp = 16.dp
    val S5: Dp = 20.dp
    val S6: Dp = 24.dp
    val S8: Dp = 32.dp
}

/** Corner radii (`tailwind.config.ts:170-174` plus Tailwind defaults; `--radius` is 8). */
object TroupeRadii {
    /** `rounded-sm`. */
    val Sm: Dp = 4.dp

    /** `rounded-md`. */
    val Md: Dp = 6.dp

    /** `rounded-lg`: buttons. */
    val Lg: Dp = 8.dp

    /** `rounded-xl`: grouped sheet cards, the sheet search field. */
    val Xl: Dp = 12.dp

    /** `rounded-t-[14px]`: the top of a `MobileSheet`. */
    val Sheet: Dp = 14.dp

    /** `rounded-2xl`: centred dialogs. */
    val Xxl: Dp = 16.dp

    val SmShape = RoundedCornerShape(Sm)
    val MdShape = RoundedCornerShape(Md)
    val LgShape = RoundedCornerShape(Lg)
    val XlShape = RoundedCornerShape(Xl)
    val XxlShape = RoundedCornerShape(Xxl)
    val SheetShape = RoundedCornerShape(topStart = Sheet, topEnd = Sheet)

    /** `rounded-full`: icon buttons, the grab handle. */
    val Full = CircleShape
}

/** Tap target floors (`DESIGN.md:21`, `ui/button.tsx:60`). */
object TroupeTouch {
    /** Every visible tap target is at least 44dp. */
    val Floor: Dp = 44.dp

    /** The hit area round a 44dp control (Compose widens small touch targets to this). */
    val Target: Dp = 48.dp
}

/** Border widths. Phone sheets draw 0.5dp; everything else 1dp (`index.css:487`). */
object TroupeHairline {
    val Thin: Dp = 0.5.dp
    val Regular: Dp = 1.dp
}

/**
 * A horizontal hairline along the top edge, from [startInset] to the end. Drawn on the canvas so
 * 0.5dp stays 0.5dp (a Divider rounds sub-pixel widths on low-density screens).
 */
fun Modifier.hairlineTop(color: Color, width: Dp = TroupeHairline.Thin, startInset: Dp = 0.dp): Modifier =
    drawBehind {
        val stroke = width.toPx()
        drawLine(
            color = color,
            start = Offset(startInset.toPx(), stroke / 2f),
            end = Offset(size.width, stroke / 2f),
            strokeWidth = stroke,
        )
    }

/** A horizontal hairline along the bottom edge. */
fun Modifier.hairlineBottom(color: Color, width: Dp = TroupeHairline.Thin, startInset: Dp = 0.dp): Modifier =
    drawBehind {
        val stroke = width.toPx()
        val y = size.height - stroke / 2f
        drawLine(color = color, start = Offset(startInset.toPx(), y), end = Offset(size.width, y), strokeWidth = stroke)
    }
