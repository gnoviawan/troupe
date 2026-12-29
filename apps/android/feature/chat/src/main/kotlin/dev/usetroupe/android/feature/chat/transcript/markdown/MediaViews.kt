package dev.usetroupe.android.feature.chat.transcript.markdown

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme

/**
 * `MediaAltChip` (`ChatMedia.tsx:80-90`): a one-line chip, max 256dp, 4dp radius, 6x2 padding,
 * `border/40` on `muted/40`, muted 15px text. Text is the alt, or "image". One that says why a
 * picture is missing gets more lines, so the reason is never cut.
 */
@Composable
fun MediaAltChip(
    alt: String,
    modifier: Modifier = Modifier,
    description: String = "Image: ${alt.ifEmpty { "image" }}",
    maxLines: Int = 1,
) {
    val colors = TroupeTheme.colors
    val label = alt.ifEmpty { "image" }
    Box(
        modifier
            .widthIn(max = 256.dp)
            .clip(TroupeRadii.SmShape)
            .background(colors.muted.copy(alpha = 0.4f))
            .border(1.dp, colors.border.copy(alpha = 0.4f), TroupeRadii.SmShape)
            .clearAndSetSemantics { contentDescription = description }
            .padding(horizontal = 6.dp, vertical = 2.dp),
    ) {
        Text(
            label,
            style = TroupeTheme.typography.caption,
            color = colors.mutedForeground,
            maxLines = maxLines,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
