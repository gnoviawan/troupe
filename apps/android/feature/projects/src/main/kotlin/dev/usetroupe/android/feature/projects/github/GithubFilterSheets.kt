package dev.usetroupe.android.feature.projects.github

import androidx.compose.foundation.background
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetGroup
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.feature.projects.shell.pressedRowFill

/**
 * A filter chip's sheet. State and assignee are pick-one: the picked row has the 10% fill and a
 * tap picks and closes. Labels is the one multi-select: rows toggle with a tick and the sheet stays.
 */
@Composable
internal fun GithubFilterSheetView(sheet: GithubFilterSheet, onEvent: (GithubHomeEvent) -> Unit) {
    val close = { onEvent(GithubHomeEvent.CloseSheet) }
    when (sheet) {
        is GithubFilterSheet.PickOne ->
            TroupeMobileSheet(visible = true, onDismissRequest = close, title = sheet.title, bodySpacing = 10.dp) {
                SheetGroup {
                    sheet.options.forEach { option ->
                        key(option.id) {
                            SheetRow(
                                title = option.label,
                                selected = option.selected,
                                onClick = { onEvent(GithubHomeEvent.Pick(sheet.kind, option.id)) },
                            )
                        }
                    }
                }
            }
        is GithubFilterSheet.Labels -> LabelsSheet(sheet = sheet, onEvent = onEvent, onDismiss = close)
    }
}

@Composable
private fun LabelsSheet(sheet: GithubFilterSheet.Labels, onEvent: (GithubHomeEvent) -> Unit, onDismiss: () -> Unit) {
    val colors = TroupeTheme.colors
    TroupeMobileSheet(visible = true, onDismissRequest = onDismiss, title = "Labels", bodySpacing = 10.dp) {
        if (sheet.loading && sheet.options.isEmpty()) {
            Box(Modifier.fillMaxWidth().heightIn(min = 96.dp), contentAlignment = Alignment.Center) {
                TroupeSpinner(
                    size = 20.dp,
                    tint = colors.mutedForeground,
                    modifier = Modifier.semantics { contentDescription = "Loading labels" },
                )
            }
        }
        sheet.error?.let { error ->
            Text(
                text = error,
                style = TroupeTheme.typography.body,
                color = colors.destructive,
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 4.dp)
                    .semantics { liveRegion = LiveRegionMode.Polite },
            )
        }
        if (!sheet.loading && sheet.error == null && sheet.options.isEmpty()) {
            Text(
                text = "This repository has no labels.",
                style = TroupeTheme.typography.body,
                color = colors.mutedForeground,
                modifier = Modifier.fillMaxWidth().padding(horizontal = 4.dp, vertical = 12.dp),
            )
        }
        if (sheet.options.isNotEmpty()) {
            SheetGroup {
                sheet.options.forEach { option ->
                    key(option.id) {
                        LabelRow(option = option, onToggle = { onEvent(GithubHomeEvent.ToggleLabel(option.id)) })
                    }
                }
            }
            SheetGroup {
                SheetRow(
                    title = "Clear labels",
                    icon = TroupeIcons.X,
                    enabled = sheet.options.any { it.selected },
                    onClick = { onEvent(GithubHomeEvent.ClearLabels) },
                )
            }
        }
    }
}

/** A multi-select row: the label, and a tick while it is on. */
@Composable
private fun LabelRow(option: GithubPick, onToggle: () -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val interaction = remember { MutableInteractionSource() }
    Row(
        Modifier
            .fillMaxWidth()
            .background(pressedRowFill(interaction))
            .toggleable(
                value = option.selected,
                interactionSource = interaction,
                indication = null,
                role = Role.Checkbox,
                onValueChange = { onToggle() },
            )
            .heightIn(min = 48.dp)
            .padding(start = 14.dp, end = 14.dp, top = 8.dp, bottom = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = option.label,
            style = type.sheetRowTitle,
            color = colors.foreground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        if (option.selected) {
            Icon(TroupeIcons.Check, contentDescription = null, tint = colors.foreground, modifier = Modifier.size(18.dp))
        }
    }
}
