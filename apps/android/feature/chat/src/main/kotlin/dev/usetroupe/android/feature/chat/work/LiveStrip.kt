package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.keycap
import dev.usetroupe.android.core.design.troupeShadow

private val StripShape = RoundedCornerShape(14.dp)
private val SegmentShape = RoundedCornerShape(9.dp)

/**
 * The live strip above the composer (mockup `.live`, 44dp): what runs now on the left, then the
 * Plan, Changes and Subagents segments on keycaps, and Parent on a subagent's screen. A segment
 * opens its Work sheet tab, the status opens the tab that explains it, Parent goes back to the
 * parent chat. With no status (an idle turn) the strip shrinks to its segments at the right.
 */
@Composable
fun LiveStripBar(strip: LiveStrip, onTap: (StripTap) -> Unit, onParent: () -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val status = strip.statusText
    Row(
        modifier
            .fillMaxWidth()
            .then(if (status == null) Modifier.wrapContentWidth(Alignment.End) else Modifier)
            .height(44.dp)
            .troupeShadow(TroupeTheme.shadows.control, StripShape, fill = colors.secondary)
            .clip(StripShape)
            .padding(start = 4.dp, end = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (status != null) {
            Row(
                Modifier
                    .weight(1f)
                    .fillMaxHeight()
                    .clip(SegmentShape)
                    .clickable(role = Role.Button, onClickLabel = "Open work") { onTap(StripTap.Status) }
                    .semantics(mergeDescendants = true) {
                        contentDescription = strip.label
                        liveRegion = LiveRegionMode.Polite
                    }
                    .padding(horizontal = 10.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                when (strip.status) {
                    is StripStatus.Working -> CometSpinner(size = 14.dp)
                    is StripStatus.Failed -> Box(Modifier.size(6.dp).background(colors.destructive, TroupeRadii.Full))
                    StripStatus.Idle -> if (strip.backgroundRunning > 0) CometSpinner(size = 14.dp)
                }
                Text(
                    text = status,
                    style = TroupeTheme.typography.row,
                    color = if (strip.status is StripStatus.Failed) colors.destructive else colors.foreground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        strip.plan?.let { plan ->
            StripSegment(TroupeIcons.ListChecks, "Plan, step ${plan.step} of ${plan.total}", onClick = { onTap(StripTap.Plan) }) {
                Text("${plan.step}/${plan.total}", style = TroupeTheme.typography.numeric.copy(fontWeight = FontWeight.Medium), color = colors.secondaryForeground, maxLines = 1)
            }
        }
        strip.changes?.let { changes ->
            val words = "Changes, ${plural(changes.files, "file")}, ${changes.added} added, ${changes.removed} removed" + if (changes.unseen) ", new" else ""
            StripSegment(TroupeIcons.FileDiff, words, onClick = { onTap(StripTap.Changes) }) {
                DiffStat(changes.added, changes.removed, alwaysShowAdded = true)
                if (changes.unseen) Box(Modifier.size(6.dp).background(colors.primary, TroupeRadii.Full))
            }
        }
        if (strip.subagents > 0) {
            StripSegment(TroupeIcons.Bot, "Subagents, ${strip.subagents}", onClick = { onTap(StripTap.Subagents) }) {
                Text("${strip.subagents}", style = TroupeTheme.typography.numeric.copy(fontWeight = FontWeight.Medium), color = colors.secondaryForeground, maxLines = 1)
            }
        }
        strip.parent?.let { parent ->
            StripSegment(TroupeIcons.ArrowUp, "Back to $parent", onClick = onParent) {
                Text("Parent", style = TroupeTheme.typography.row.copy(fontWeight = FontWeight.Medium), color = colors.secondaryForeground, maxLines = 1)
            }
        }
    }
}

/** One keycap segment: the strip's 44dp tall to the touch (Compose widens it to 48dp), 36dp of keycap drawn. */
@Composable
private fun StripSegment(icon: ImageVector, label: String, onClick: () -> Unit, content: @Composable RowScope.() -> Unit) {
    val interaction = remember { MutableInteractionSource() }
    Box(
        Modifier
            .fillMaxHeight()
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
            .semantics(mergeDescendants = true) { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        Row(
            Modifier
                .height(36.dp)
                .keycap(SegmentShape)
                .background(pressFill(interaction), SegmentShape)
                .padding(horizontal = 10.dp)
                .fillMaxHeight(),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(icon, contentDescription = null, tint = TroupeTheme.colors.mutedForeground, modifier = Modifier.size(16.dp))
            content()
        }
    }
}
