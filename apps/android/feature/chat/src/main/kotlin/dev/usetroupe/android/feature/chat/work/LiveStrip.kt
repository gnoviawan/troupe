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
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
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
import dev.usetroupe.android.core.design.troupeShadow

private val StripShape = RoundedCornerShape(14.dp)
private val SegmentShape = RoundedCornerShape(9.dp)

/**
 * The live strip above the composer (v2 `.live`, 44dp): a muted spinner, the short word and its
 * time on the left, then the Subagents, Background and Changes segments, each a mark and a count,
 * and Parent on a subagent's screen. A segment opens its Work sheet tab, the word opens the tab that
 * explains it. With no word the strip shrinks to its segments at the right.
 */
@Composable
fun LiveStripBar(strip: LiveStrip, onTap: (StripTap) -> Unit, onParent: () -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val full = strip.statusText
    val short = strip.shortStatusText
    // The word never ends in "…": when it overflows beside the segments, the short word stands in.
    var tight by remember(full, short) { mutableStateOf(false) }
    val status = if (tight && short != null) short else full
    Row(
        modifier
            .fillMaxWidth()
            .then(if (status == null) Modifier.wrapContentWidth(Alignment.End) else Modifier)
            .height(44.dp)
            .testTag("live-strip")
            .troupeShadow(TroupeTheme.shadows.control, StripShape, fill = colors.secondary)
            .clip(StripShape)
            .padding(start = 4.dp, end = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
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
                    is StripStatus.Failed -> Box(Modifier.size(6.dp).background(colors.destructive, TroupeRadii.Full))
                    else -> CometSpinner(size = 13.dp)
                }
                Text(
                    text = status,
                    style = TroupeTheme.typography.row.copy(fontWeight = FontWeight.Medium),
                    color = if (strip.status is StripStatus.Failed) colors.destructive else colors.foreground,
                    maxLines = 1,
                    softWrap = false,
                    overflow = TextOverflow.Ellipsis,
                    onTextLayout = { if (it.hasVisualOverflow && short != null && !tight) tight = true },
                    modifier = Modifier.weight(1f, fill = false),
                )
                (strip.status as? StripStatus.Working)?.sinceMs?.let { StripTime(it) }
            }
        }
        strip.subagents?.let { seg ->
            StripSegment(TroupeIcons.Bot, "Subagents, ${seg.count}" + if (seg.running) ", running" else "", onClick = { onTap(StripTap.Subagents) }) {
                SegmentCountText(seg.count)
                if (seg.running) CometSpinner(size = 11.dp)
            }
        }
        strip.background?.let { seg ->
            StripSegment(TroupeIcons.Terminal, "Background, ${seg.count}" + if (seg.running) ", running" else "", onClick = { onTap(StripTap.Background) }) {
                SegmentCountText(seg.count)
                if (seg.running) CometSpinner(size = 11.dp)
            }
        }
        strip.changes?.let { changes ->
            val words = "Changes, ${plural(changes.files, "file")}" + if (changes.unseen) ", new" else ""
            StripSegment(TroupeIcons.FileDiff, words, onClick = { onTap(StripTap.Changes) }) {
                SegmentCountText(changes.files)
                if (changes.unseen) Box(Modifier.size(6.dp).background(colors.primary, TroupeRadii.Full))
            }
        }
        strip.parent?.let { parent ->
            StripSegment(TroupeIcons.ArrowUp, "Back to $parent", onClick = onParent) {
                Text("Parent", style = TroupeTheme.typography.row.copy(fontWeight = FontWeight.Medium), color = colors.secondaryForeground, maxLines = 1)
            }
        }
    }
}

/** The live word's time: the only part of the strip that reads the clock, so only it recomposes per tick. */
@Composable
private fun StripTime(sinceMs: Long) {
    val now = LocalWorkEnvironment.current.nowMs
    if (now < sinceMs) return
    Text(formatStepDuration(now - sinceMs), style = TroupeTheme.typography.numeric, color = TroupeTheme.colors.mutedForeground, maxLines = 1, softWrap = false)
}

@Composable
private fun SegmentCountText(count: Int) {
    Text("$count", style = TroupeTheme.typography.numeric.copy(fontWeight = FontWeight.Medium), color = TroupeTheme.colors.secondaryForeground, maxLines = 1)
}

/** One segment: as tall as the strip to the touch, no keycap (v2 `.live .seg`). */
@Composable
private fun StripSegment(icon: ImageVector, label: String, onClick: () -> Unit, content: @Composable RowScope.() -> Unit) {
    val interaction = remember { MutableInteractionSource() }
    Row(
        Modifier
            .fillMaxHeight()
            .clip(SegmentShape)
            .background(pressFill(interaction), SegmentShape)
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
            .semantics(mergeDescendants = true) { contentDescription = label }
            .padding(horizontal = 9.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, contentDescription = null, tint = TroupeTheme.colors.mutedForeground, modifier = Modifier.size(16.dp))
        content()
    }
}
