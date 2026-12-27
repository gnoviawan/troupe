package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeTheme

/** Words of the tool list. */
internal val ToolText: Map<String, CardDrawing> = drawings {
    draw("Title") { CardWords(it.text("text"), titleStyle(it.text("size")), modifier = Modifier.semantics { heading() }) }
    draw("Text") { CardWords(it.text("text")) }
    draw("Caption") { CardWords(it.text("text"), TroupeTheme.typography.caption, cardInk().quiet) }
    draw("Label") { CardWords(it.text("text"), TroupeTheme.typography.button) }
}

/** The size a title names. The largest are often numbers that change under a slider, so their figures are of one width. */
@Composable
internal fun titleStyle(size: String): TextStyle {
    val (font, line) = when (size) {
        "sm" -> 15 to 24
        "lg" -> 18 to 26
        "xl" -> 20 to 28
        "2xl" -> 24 to 32
        "3xl" -> 30 to 38
        else -> 17 to 24
    }
    return TroupeTheme.typography.body.copy(
        fontSize = font.sp,
        lineHeight = line.sp,
        fontWeight = FontWeight.SemiBold,
        fontFeatureSettings = if (font >= 20) "tnum" else null,
    )
}
