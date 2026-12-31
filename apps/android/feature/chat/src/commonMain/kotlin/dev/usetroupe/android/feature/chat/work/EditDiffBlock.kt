package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.ShimmerText
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineTop
import dev.usetroupe.android.core.model.ToolCallContent

/** Rows the collapsed preview shows before the fade (`COLLAPSED_ROWS`, `EditDiffBlock.tsx:12`). */
const val COLLAPSED_DIFF_ROWS = 4

/**
 * An inline edit: a file header (tap opens the file at the first changed line) over four diff rows
 * that fade out; a tap on the rows shows the whole diff, scrolling past 192dp. One way: there is no
 * collapse back, and no animation (`EditDiffBlock.tsx`).
 */
@Composable
fun EditDiffBlock(
    diff: ToolCallContent.Diff,
    modifier: Modifier = Modifier,
    running: Boolean = false,
    failed: Boolean = false,
    onOpenFile: ((path: String, line: Int) -> Unit)? = null,
    initiallyExpanded: Boolean = false,
) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val lines = remember(diff.oldText, diff.newText) { diffLines(diff.oldText, diff.newText) }
    val added = lines.count { it.type == DiffLineType.Added }
    val removed = lines.count { it.type == DiffLineType.Removed }
    val change = remember(lines) { firstChange(lines) }
    var expanded by rememberSaveable(diff.path, diff.newText.length) { mutableStateOf(initiallyExpanded) }

    val name = baseName(diff.path)
    val start = if (change != null) maxOf(0, change.index - 1) else 0
    val hasMoreBelow = lines.size > start + COLLAPSED_DIFF_ROWS
    val collapsible = start > 0 || hasMoreBelow
    val collapsed = collapsible && !expanded
    val visible = if (collapsed) lines.subList(start, minOf(lines.size, start + COLLAPSED_DIFF_ROWS)) else lines
    val openLine = change?.line ?: 1

    val headerInteraction = remember { MutableInteractionSource() }
    val headerPressed by headerInteraction.collectIsPressedAsState()
    Column(
        modifier
            .fillMaxWidth()
            .padding(vertical = 4.dp)
            .border(1.dp, colors.border.copy(alpha = 0.5f), TroupeRadii.MdShape)
            .background(colors.background.copy(alpha = 0.5f), TroupeRadii.MdShape),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = ChatRowMinHeight)
                .background(if (headerPressed) colors.muted.copy(alpha = 0.5f) else Color.Transparent)
                .then(
                    if (onOpenFile != null) {
                        Modifier
                            .clickable(interactionSource = headerInteraction, indication = null, role = Role.Button) {
                                onOpenFile(diff.path, openLine)
                            }
                            .semantics { contentDescription = "Open $name at line $openLine" }
                    } else {
                        Modifier
                    },
                )
                .padding(horizontal = 10.dp, vertical = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            // Stand-in for the Material file-type icon (`MaterialFileIcon`).
            Icon(TroupeIcons.File, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
            Box(Modifier.weight(1f, fill = false)) {
                if (running) {
                    ShimmerText(text = name, style = type.row)
                } else {
                    Text(
                        name,
                        style = type.row,
                        color = if (failed) colors.destructive else colors.foreground,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            DiffStat(added, removed, alwaysShowAdded = true)
            if (failed) Icon(TroupeIcons.AlertCircle, contentDescription = "Failed", tint = colors.destructive, modifier = Modifier.size(12.dp))
        }
        if (lines.isNotEmpty()) {
            val rows = Modifier
                .fillMaxWidth()
                .hairlineTop(colors.border.copy(alpha = 0.4f), width = 1.dp)
                .then(
                    when {
                        collapsed && hasMoreBelow -> Modifier
                            .graphicsLayer(compositingStrategy = CompositingStrategy.Offscreen)
                            .drawWithContent {
                                drawContent()
                                drawRect(
                                    brush = Brush.verticalGradient(0.45f to Color.Black, 1f to Color.Transparent),
                                    blendMode = BlendMode.DstIn,
                                )
                            }
                        collapsed -> Modifier
                        else -> Modifier.heightIn(max = 192.dp).verticalScroll(rememberScrollState())
                    },
                )
                .then(
                    if (collapsed) {
                        Modifier
                            .clickable(role = Role.Button) { expanded = true }
                            .semantics { contentDescription = "Show full diff of $name" }
                    } else {
                        Modifier
                    },
                )
                .padding(8.dp)
            Column(rows) { DiffRows(visible) }
        }
    }
}

/**
 * Gutter-numbered diff rows over red and green tints; the code wraps (`DiffRows`,
 * `DiffPreview.tsx:61-88`). Syntax colours are a follow-up: rows draw in their tone.
 */
@Composable
fun DiffRows(lines: List<DiffLine>) {
    val colors = TroupeTheme.colors
    val code = TroupeTheme.typography.code.copy(lineHeight = 24.4.sp)
    for (line in lines) {
        val fold = line.type == DiffLineType.Context && line.text == DIFF_FOLD
        val (fill, ink) = when (line.type) {
            DiffLineType.Added -> colors.diffAdded.copy(alpha = 0.1f) to colors.diffAddedForeground
            DiffLineType.Removed -> colors.destructive.copy(alpha = 0.1f) to colors.destructive
            DiffLineType.Context -> Color.Transparent to (if (fold) colors.mutedForeground.copy(alpha = 0.5f) else colors.mutedForeground)
        }
        Row(Modifier.fillMaxWidth().background(fill)) {
            Text(
                text = (line.newLine ?: line.oldLine)?.toString().orEmpty(),
                style = TroupeTheme.typography.numeric.copy(fontFamily = code.fontFamily, lineHeight = code.lineHeight),
                color = colors.mutedForeground.copy(alpha = 0.5f),
                textAlign = TextAlign.End,
                maxLines = 1,
                modifier = Modifier.width(40.dp).padding(end = 8.dp),
            )
            Text(
                text = when (line.type) {
                    DiffLineType.Added -> "+"
                    DiffLineType.Removed -> "−"
                    DiffLineType.Context -> " "
                },
                style = code,
                color = ink,
                modifier = Modifier.width(16.dp).alpha(0.6f),
            )
            Text(text = line.text, style = code, color = ink, modifier = Modifier.weight(1f))
        }
    }
}
