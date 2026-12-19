package dev.usetroupe.android.feature.chat.transcript.markdown

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme

/**
 * `MediaAltChip` (`ChatMedia.tsx:80-90`): a one-line chip, max 256dp, 4dp radius, 6x2 padding,
 * `border/40` on `muted/40`, muted 15px text. Text is the alt, or "image".
 */
@Composable
fun MediaAltChip(alt: String, modifier: Modifier = Modifier, onClick: (() -> Unit)? = null) {
    val colors = TroupeTheme.colors
    val label = alt.ifEmpty { "image" }
    Box(
        modifier
            .widthIn(max = 256.dp)
            .clip(TroupeRadii.SmShape)
            .background(colors.muted.copy(alpha = 0.4f))
            .border(1.dp, colors.border.copy(alpha = 0.4f), TroupeRadii.SmShape)
            .then(
                if (onClick != null) {
                    Modifier.clickable(role = Role.Image, onClickLabel = "Open image") { onClick() }
                } else {
                    Modifier
                },
            )
            .semantics { contentDescription = "Open image: $label" }
            .padding(horizontal = 6.dp, vertical = 2.dp),
    ) {
        Text(
            label,
            style = TroupeTheme.typography.caption,
            color = colors.mutedForeground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/**
 * A gallery tile (`ChatMedia.tsx:230-281`): 112dp square, 12dp radius, `muted` fill. Without a
 * loader it is the `GalleryAltTile`: `muted/50`, 8dp padding, the alt chip centred.
 */
@Composable
internal fun GalleryTile(image: MdImage, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val label = image.alt.ifEmpty { "image" }
    Box(
        Modifier
            .size(112.dp)
            .clip(TroupeRadii.XlShape)
            .background(colors.muted.copy(alpha = 0.5f))
            .clickable(role = Role.Image, onClickLabel = "Open image") { onClick() }
            .semantics { contentDescription = "Open image: $label" }
            .padding(8.dp),
        contentAlignment = Alignment.Center,
    ) {
        MediaAltChip(image.alt)
    }
}
