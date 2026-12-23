package dev.usetroupe.android.feature.chat.transcript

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
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme

/**
 * What the transcript's foot says while a message is back in the composer (v2 G2 `.notice`). The
 * mockup's "Later turns are replaced" needs a host route that rewinds a chat to a message; there is
 * none (`crates/troupe-protocol/src/ws`, and the PWA's Edit only seeds the composer,
 * `AgentChatPanel.tsx:1033`), so the copy says what really happens.
 */
internal const val EDITING_NOTICE = "Editing your message. It sends as a new message after the replies so far."

/** v2 `.notice`: a 16dp pencil 2dp down, 10dp before muted 14/20 text. */
@Composable
internal fun EditingNotice(modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Row(
        modifier
            .fillMaxWidth()
            .padding(vertical = 2.dp)
            .semantics { liveRegion = LiveRegionMode.Polite },
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Icon(TroupeIcons.Edit, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.padding(top = 2.dp).size(16.dp))
        Text(EDITING_NOTICE, style = TroupeTheme.typography.row.copy(fontSize = 14.sp, lineHeight = 20.sp), color = colors.mutedForeground)
    }
}

/**
 * The composer's edit label (v2 G2): "Edit message" at the start and "Cancel" at the end, 13sp
 * muted, above the input. Cancel clears the draft and leaves edit mode; Compose widens its 24dp
 * row to the 48dp touch minimum.
 */
@Composable
fun EditMessageLabel(onCancel: () -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val style = TroupeTheme.typography.caption.copy(fontSize = 13.sp, lineHeight = 18.sp)
    Row(modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Text("Edit message", style = style, color = colors.mutedForeground, modifier = Modifier.weight(1f))
        Box(
            Modifier
                .heightIn(min = 24.dp)
                .clickable(role = Role.Button, onClickLabel = "Cancel editing", onClick = onCancel)
                .padding(horizontal = 8.dp),
            contentAlignment = Alignment.Center,
        ) {
            Text("Cancel", style = style, color = colors.mutedForeground)
        }
    }
}
