package dev.usetroupe.android.core.design

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.isSpecified
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/**
 * A [SectionLabel] that opens a page: the computer over its settings. At least 52dp, in the words'
 * size of a row, a heading for a screen reader.
 *
 * @param lamp the 7dp lamp in front: `connection` when the computer is there
 * @param state what the lamp shows, in words ("Offline")
 * @param showState false for the normal state, which only a screen reader says
 * @param action what a tap does, for a screen reader ("Manage computers")
 */
@Composable
fun SectionLink(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    lamp: Color = Color.Unspecified,
    state: String? = null,
    showState: Boolean = true,
    action: String? = null,
) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    Row(
        modifier
            .fillMaxWidth()
            .clickable(interactionSource = null, indication = null, onClickLabel = action, role = Role.Button, onClick = onClick)
            .pressFill()
            .semantics {
                heading()
                if (state != null && !showState) stateDescription = state
            }
            .heightIn(min = TroupeLayout.SheetRow)
            .padding(start = LocalTextEdge.current, end = TroupeLayout.RowEnd, top = 20.dp, bottom = 2.dp),
        horizontalArrangement = Arrangement.spacedBy(7.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (lamp.isSpecified) Box(Modifier.size(7.dp).background(lamp, TroupeRadii.Full))
        Text(
            text,
            style = type.listTitle.copy(fontWeight = FontWeight.Normal),
            color = colors.secondaryForeground,
            maxLines = if (largeText()) 2 else 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f, fill = false),
        )
        if (state != null && showState) Text(state, style = type.listSecond, color = colors.mutedForeground, maxLines = 1)
        Icon(TroupeIcons.ChevronRight, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(15.dp).mirrorInRtl())
    }
}
