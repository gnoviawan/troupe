package dev.usetroupe.android.feature.chat.files

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.CardTitle
import dev.usetroupe.android.core.design.RaisedCard
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.work.DiffLine
import dev.usetroupe.android.feature.chat.work.DiffLineType

private val DiffShape = RoundedCornerShape(10.dp)

/**
 * The computer saved a newer version under this draft (mockup `f-conflict`). It stays until the
 * person picks a side. Neither button is primary: both lose something, and the words say what. They
 * scroll and the buttons do not.
 */
@Composable
internal fun ConflictCard(name: String, conflict: ConflictUi, onEvent: (FileViewEvent) -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val computer = conflict.computer
    RaisedCard(modifier.padding(bottom = 8.dp).testTag("file-conflict"), padding = PaddingValues(start = TroupeLayout.RaisedInset, end = TroupeLayout.RaisedEnd, top = 14.dp, bottom = 14.dp)) {
        Column(
            Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()).padding(bottom = 12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                Icon(TroupeIcons.AlertTriangle, contentDescription = null, tint = colors.warning, modifier = Modifier.size(18.dp))
                CardTitle("$name changed on $computer")
            }
            Text(
                "A newer version was saved on $computer while you were editing here. Your draft is safe until you choose. Keeping it replaces $computer's version.",
                style = TroupeTheme.typography.listSecond,
                color = colors.mutedForeground,
            )
            if (conflict.theirs.isNotEmpty() || conflict.mine.isNotEmpty()) {
                Column(Modifier.fillMaxWidth().clip(DiffShape)) {
                    if (conflict.theirs.isNotEmpty()) {
                        DiffHeader(conflict.theirsLine?.let { "$computer changed line $it" } ?: "$computer changed")
                        conflict.theirs.forEach { ConflictDiffRow(it) }
                    }
                    if (conflict.mine.isNotEmpty()) {
                        DiffHeader(conflict.mineLine?.let { "You changed line $it" } ?: "You changed")
                        conflict.mine.forEach { ConflictDiffRow(it) }
                    }
                }
            }
        }
        ButtonRow {
            TroupeButton("Keep my draft", { onEvent(FileViewEvent.KeepMine) }, variant = TroupeButtonVariant.Secondary, size = TroupeButtonSize.Phone, enabled = !conflict.resolving)
            TroupeButton("Use $computer's version", { onEvent(FileViewEvent.UseTheirs) }, variant = TroupeButtonVariant.Secondary, size = TroupeButtonSize.Phone, enabled = !conflict.resolving)
        }
    }
}

@Composable
private fun DiffHeader(text: String) {
    val colors = TroupeTheme.colors
    Text(
        text,
        style = TroupeTheme.typography.caption,
        color = colors.mutedForeground,
        modifier = Modifier
            .fillMaxWidth()
            .background(colors.muted)
            .padding(horizontal = 10.dp, vertical = 4.dp)
            .semantics { heading() },
    )
}

@Composable
private fun ConflictDiffRow(line: DiffLine) {
    val colors = TroupeTheme.colors
    val (fill, ink, sign) = when (line.type) {
        DiffLineType.Added -> Triple(colors.diffAdded.copy(alpha = 0.1f), colors.diffAddedForeground, "+")
        DiffLineType.Removed -> Triple(colors.destructive.copy(alpha = 0.1f), colors.destructive, "−")
        DiffLineType.Context -> Triple(Color.Transparent, colors.mutedForeground, " ")
    }
    val spoken = when (line.type) {
        DiffLineType.Added -> "Added"
        DiffLineType.Removed -> "Removed"
        DiffLineType.Context -> "Unchanged"
    }
    val style = fileCodeStyle()
    Row(Modifier.fillMaxWidth().background(fill).semantics(mergeDescendants = true) {}) {
        Text(
            sign,
            style = style,
            color = ink,
            textAlign = TextAlign.Center,
            modifier = Modifier.width(22.dp).clearAndSetSemantics { contentDescription = spoken },
        )
        Text(
            line.text,
            style = style,
            color = colors.foreground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f).padding(end = 10.dp),
        )
    }
}
