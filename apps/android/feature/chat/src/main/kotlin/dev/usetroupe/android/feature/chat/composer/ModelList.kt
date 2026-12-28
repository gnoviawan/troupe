package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.selectable
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.pressFill
import dev.usetroupe.android.core.design.softEdges

private val ListTop = 4.dp
private val ListEnd = 20.dp

/**
 * All the models. It opens with the picked one a third down, and while it is searched at its first hit.
 *
 * @param bottom what it keeps free under its last row, when nothing stands under the list
 */
@Composable
internal fun ModelList(list: ModelListState.Loaded, query: String, searching: Boolean, enabled: Boolean, bottom: Dp, onPick: (ModelChoice) -> Unit, modifier: Modifier = Modifier) {
    var open by remember { mutableStateOf(setOfNotNull(familyOf(list.models, list.currentModelId))) }
    val rows = remember(list.models, query, open) { modelRows(list.models, query, open) }
    if (rows.isEmpty()) {
        RowNote("No model has that name.", modifier)
        return
    }
    BoxWithConstraints(modifier) {
        val third = constraints.maxHeight / 3
        val state = remember(searching) {
            val at = rows.indexOfFirst { it is ModelRow.Model && it.model.id == list.currentModelId }
            if (searching || at <= 0) LazyListState() else LazyListState(at, -third)
        }
        LaunchedEffect(state, query) { if (searching) state.scrollToItem(0) }
        LazyColumn(
            Modifier.fillMaxSize().testTag("picker-models").softEdges(state),
            state = state,
            contentPadding = PaddingValues(top = ListTop, bottom = maxOf(ListEnd, bottom)),
        ) {
            items(rows, key = { it.key }, contentType = { it::class }) { row ->
                when (row) {
                    is ModelRow.Heading -> Text(
                        row.title,
                        style = TroupeTheme.typography.sectionLabel,
                        color = TroupeTheme.colors.mutedForeground,
                        modifier = Modifier.padding(start = 12.dp, top = 14.dp, end = 12.dp, bottom = 6.dp).semantics { heading() },
                    )
                    is ModelRow.Family -> FamilyLine(row) { open = if (row.open) open - row.key else open + row.key }
                    is ModelRow.Model -> {
                        val picked = row.model.id == list.currentModelId
                        PickLine(
                            title = row.model.name,
                            about = row.model.description,
                            level = row.model.lastEffort.takeIf { !picked },
                            picked = picked,
                            enabled = enabled,
                            onClick = { onPick(row.model) },
                            modifier = Modifier.testTag("picker-model-${row.model.id}"),
                        )
                    }
                }
            }
        }
    }
}

/** What chats ran on last, each with its agent and its level. */
@Composable
internal fun RecentList(picker: ModelPickerState, bottom: Dp, onPick: (RecentPick) -> Unit, modifier: Modifier = Modifier) {
    val state = remember { LazyListState() }
    val current = (picker.models as? ModelListState.Loaded)?.currentModelId
    val effort = (picker.settings as? ModelSettings.Offered)?.effort?.value
    LazyColumn(modifier.testTag("picker-recents").softEdges(state), state = state, contentPadding = PaddingValues(top = ListTop, bottom = maxOf(ListEnd, bottom))) {
        items(picker.recent) { pick ->
            val agent = picker.agents.firstOrNull { it.id == pick.agentId }
            PickLine(
                title = pick.model,
                level = pick.effort?.name,
                picked = pick.agentId == picker.pickedId && pick.modelId == current && pick.effort?.value == effort,
                enabled = picker.enabled,
                onClick = { onPick(pick) },
                spoken = listOfNotNull(pick.model, pick.effort?.name, agent?.name).joinToString(", "),
                modifier = Modifier.testTag("picker-recent-${pick.agentId}-${pick.modelId}"),
                leading = { EntryGlyph(agent?.name ?: pick.agentId, agent?.logo, size = 18.dp) },
            )
        }
    }
}

/**
 * Something to pick: from 48dp, the picked one filled with `foreground` at 10% and round corners.
 *
 * @param level the effort it was last used with, at the end
 * @param spoken what a screen reader says in place of the words, when the logo says something too
 */
@Composable
internal fun PickLine(
    title: String,
    picked: Boolean,
    enabled: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    about: String? = null,
    level: String? = null,
    spoken: String? = null,
    leading: (@Composable () -> Unit)? = null,
) {
    val colors = TroupeTheme.colors
    val ink = if (enabled) colors.foreground else colors.disabledForeground
    ListLine(
        modifier
            .clip(TroupeRadii.ButtonShape)
            .background(if (picked) colors.foreground.copy(alpha = 0.10f) else colors.foreground.copy(alpha = 0f))
            .selectable(picked, interactionSource = null, indication = null, enabled = enabled, role = Role.RadioButton, onClick = onClick)
            .then(if (spoken == null) Modifier else Modifier.semantics { contentDescription = spoken })
            .pressFill(enabled),
    ) {
        leading?.invoke()
        Column(Modifier.weight(1f)) {
            Text(title, style = TroupeTheme.typography.listTitle.copy(fontWeight = FontWeight.Normal), color = ink, maxLines = 3, overflow = TextOverflow.Ellipsis)
            if (about != null) Text(about, style = TroupeTheme.typography.meta, color = colors.mutedForeground, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
        if (level != null) Text(level, style = TroupeTheme.typography.listSecond, color = colors.mutedForeground, maxLines = 1)
    }
}

/** The names that are nearly the same, on one line. */
@Composable
private fun FamilyLine(row: ModelRow.Family, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    ListLine(
        Modifier
            .testTag("picker-family-${row.word}")
            .clip(TroupeRadii.ButtonShape)
            .clickable(interactionSource = null, indication = null, role = Role.Button, onClick = onClick)
            .semantics { stateDescription = if (row.open) "Open" else "Closed" }
            .pressFill(),
    ) {
        Text(row.word, style = TroupeTheme.typography.listTitle.copy(fontWeight = FontWeight.Normal), color = colors.foreground, modifier = Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
        Text("${row.count}", style = TroupeTheme.typography.listSecond, color = colors.mutedForeground)
        Icon(if (row.open) TroupeIcons.ChevronUp else TroupeIcons.ChevronDown, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(18.dp))
    }
}

@Composable
private fun ListLine(modifier: Modifier, content: @Composable RowScope.() -> Unit) = Row(
    modifier.fillMaxWidth().heightIn(min = 48.dp).padding(horizontal = 12.dp, vertical = 6.dp),
    horizontalArrangement = Arrangement.spacedBy(10.dp),
    verticalAlignment = Alignment.CenterVertically,
    content = content,
)
