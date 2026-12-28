package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.ConnectorLogo
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.fadeEnd

/** A quiet chip of the open composer: words and a glyph on the card itself, a fill only while pressed. */
@Composable
internal fun QuietChip(
    description: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    state: String? = null,
    content: @Composable RowScope.() -> Unit,
) {
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Row(
        modifier
            .clip(TroupeRadii.ButtonShape)
            .background(if (pressed && enabled) TroupeTheme.colors.foreground.copy(alpha = 0.06f) else Color.Transparent)
            .clickable(interactionSource = interaction, indication = null, enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics {
                contentDescription = description
                if (state != null) stateDescription = state
            }
            .heightIn(min = 40.dp)
            .padding(horizontal = 9.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
        content = content,
    )
}

@Composable
private fun RowScope.ChipWord(text: String, color: Color = TroupeTheme.colors.secondaryForeground, most: Dp = Dp.Unspecified) {
    Text(
        text,
        style = TroupeTheme.typography.control,
        color = color,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        modifier = if (most == Dp.Unspecified) Modifier.weight(1f, fill = false) else Modifier.widthIn(max = most),
    )
}

/**
 * The tools of an open composer after `+`: the model with its effort, then the mode in a word. The row
 * scrolls sideways when the words are long or large, so Send keeps its place. The model has at most the
 * width of the line, so its words end where a reader sees it.
 */
@Composable
internal fun ModelAndMode(picker: ModelPickerState, context: ContextMeter?, onPicker: (ModelPickerEvent) -> Unit) {
    val scroll = rememberScrollState()
    Layout(
        content = {
            ModelChip(picker, context, onClick = { onPicker(ModelPickerEvent.Open) })
            val mode = picker.launcherModes.firstOrNull { it.id == picker.modeId }
            if (mode != null) ModeChip(mode, picker.modeAgent, picker.enabled, onClick = { onPicker(ModelPickerEvent.OpenMode) })
        },
        modifier = Modifier.fillMaxWidth().fadeEnd(scroll).horizontalScroll(scroll),
    ) { chips, constraints ->
        // Inside the scroll only the least width still says how wide the line is. A parent that asks for a size gives none.
        val line = if (constraints.minWidth > 0) constraints.minWidth else Constraints.Infinity
        val gap = 2.dp.roundToPx()
        val placed = chips.mapIndexed { i, chip -> chip.measure(if (i == 0) Constraints(maxWidth = line) else Constraints()) }
        val height = placed.maxOf { it.height }
        layout(maxOf(constraints.minWidth, placed.sumOf { it.width } + gap * (placed.size - 1)), height) {
            var x = 0
            placed.forEach {
                it.placeRelative(x, (height - it.height) / 2)
                x += it.width + gap
            }
        }
    }
}

/** In a chat the ring round the logo is how full the agent's context is. */
@Composable
private fun ModelChip(picker: ModelPickerState, context: ContextMeter?, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val quiet = if (picker.enabled) colors.mutedForeground else colors.disabledForeground
    QuietChip(
        description = pillDescription(picker),
        onClick = onClick,
        enabled = picker.enabled,
        state = context?.let { "Context ${it.percent}% full" },
        modifier = Modifier.testTag("agent-picker"),
    ) {
        val tint = if (picker.enabled) colors.foreground.copy(alpha = 0.8f) else colors.disabledForeground
        when {
            picker.pending -> TroupeSpinner(size = 15.dp, tint = colors.mutedForeground)
            context != null -> ContextRing(context) { AgentGlyph(picker.logo, size = 11.dp, tint = tint) }
            else -> AgentGlyph(picker.logo, size = 15.dp, tint = tint)
        }
        NameAndTail(
            name = { ChipWord(picker.label, if (picker.enabled) colors.secondaryForeground else colors.disabledForeground, most = 200.dp) },
            tail = {
                pillTail(picker)?.let {
                    Text(it, style = TroupeTheme.typography.control, fontWeight = FontWeight.Normal, color = quiet, maxLines = 1)
                }
            },
        )
    }
}

/** [tail] stands behind [name] only while both have room. The sheet behind the chip shows it too. */
@Composable
private fun NameAndTail(name: @Composable () -> Unit, tail: @Composable () -> Unit) {
    Layout(contents = listOf(name, tail)) { (names, tails), constraints ->
        val gap = 6.dp.roundToPx()
        val first = names.single().measure(Constraints(maxWidth = constraints.maxWidth))
        val rest = tails.firstOrNull()?.measure(Constraints())?.takeIf { first.width + gap + it.width <= constraints.maxWidth }
        val height = maxOf(first.height, rest?.height ?: 0)
        layout(first.width + if (rest == null) 0 else gap + rest.width, height) {
            first.placeRelative(0, (height - first.height) / 2)
            rest?.placeRelative(first.width + gap, (height - rest.height) / 2)
        }
    }
}

@Composable
private fun ModeChip(mode: LauncherMode, agentId: String?, enabled: Boolean, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val warning = modeWarning(agentId, mode.id)
    val loud = warning != null && enabled
    QuietChip(description = "Mode: ${mode.title}", onClick = onClick, enabled = enabled, state = warning, modifier = Modifier.testTag("mode-picker")) {
        val quiet = if (enabled) colors.secondaryForeground else colors.disabledForeground
        Icon(modeIcon(agentId, mode.id), contentDescription = null, tint = if (loud) colors.warning else quiet, modifier = Modifier.size(16.dp))
        ChipWord(mode.chip, if (loud) colors.warning else quiet, most = 160.dp)
    }
}

/** Over the draft of a new chat: where it goes. The project, its branch, and the connectors that are on. */
@Composable
internal fun NewChatContext(state: LauncherUiState, onEvent: (LauncherEvent) -> Unit) {
    val branch = state.branchLabel
    Layout(
        contents = listOf(
            {
                val project = state.projectName
                PlaceChip(
                    icon = if (project == null) TroupeIcons.MessageSquare else TroupeIcons.Folder,
                    label = project ?: "Quick chat",
                    description = if (project == null) "Quick chat, no project, change" else "Project $project, change",
                    enabled = state.projects.isNotEmpty() || state.workspace != null,
                    onClick = { onEvent(LauncherEvent.OpenProjects) },
                    modifier = Modifier.testTag("launcher-project"),
                )
                if (branch != null) {
                    PlaceChip(
                        icon = if (state.workspace?.mode == WorkspaceMode.New) TroupeIcons.GitMerge else TroupeIcons.GitBranch,
                        label = branch,
                        description = listOfNotNull("Branch $branch", state.workspace?.mode?.label?.takeIf { it != branch }, "change".takeIf { state.workspace != null }).joinToString(", "),
                        enabled = state.workspace != null,
                        onClick = { onEvent(LauncherEvent.OpenWorkspace) },
                        modifier = Modifier.testTag("launcher-branch"),
                    )
                }
            },
            { if (state.connectors.isNotEmpty()) ConnectorsChip(state.connectors, onClick = { onEvent(LauncherEvent.OpenConnectors) }) },
        ),
        modifier = Modifier.fillMaxWidth().padding(start = 11.dp, top = 5.dp, end = 8.dp),
    ) { (places, connectors), constraints ->
        // The names share what the logos leave. A short one takes what it needs, and a long one the rest.
        val gap = 2.dp.roundToPx()
        val logos = connectors.map { it.measure(Constraints()) }
        var room = constraints.maxWidth - logos.sumOf { it.width + gap }
        val needs = places.map { it.maxIntrinsicWidth(Constraints.Infinity) }
        val widths = IntArray(places.size)
        needs.indices.sortedBy { needs[it] }.forEachIndexed { done, i ->
            widths[i] = minOf(needs[i], (room - gap * (places.size - done - 1)) / (places.size - done)).coerceAtLeast(0)
            room -= widths[i] + gap
        }
        val all = places.mapIndexed { i, place -> place.measure(Constraints(maxWidth = widths[i])) } + logos
        val height = all.maxOf { it.height }
        layout(constraints.maxWidth, height) {
            var x = 0
            all.forEach {
                it.placeRelative(x, (height - it.height) / 2)
                x += it.width + gap
            }
        }
    }
}

@Composable
private fun PlaceChip(icon: ImageVector, label: String, description: String, enabled: Boolean, onClick: () -> Unit, modifier: Modifier = Modifier) {
    val muted = TroupeTheme.colors.mutedForeground
    QuietChip(description, onClick, modifier, enabled) {
        Icon(icon, contentDescription = null, tint = muted, modifier = Modifier.size(16.dp))
        ChipWord(label)
        if (enabled) Icon(TroupeIcons.ChevronDown, contentDescription = null, tint = muted, modifier = Modifier.size(14.dp))
    }
}

/** The logos of the connectors that are on, laid over each other; more than three end in a number. */
@Composable
private fun ConnectorsChip(connectors: List<LauncherConnector>, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    QuietChip(
        description = "Connectors: ${connectors.joinToString(", ") { it.name }}, change",
        onClick = onClick,
        modifier = Modifier.testTag("launcher-connectors"),
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy((-3).dp)) {
            val shown = if (connectors.size <= LOGOS) connectors else connectors.take(LOGOS - 1)
            shown.forEach { connector -> ConnectorTile { ConnectorLogo(connector.logoUrl, 14.dp) } }
            if (shown.size < connectors.size) ConnectorTile { TileWord("+${connectors.size - shown.size}", colors.mutedForeground) }
        }
    }
}

private const val LOGOS = 3

@Composable
private fun ConnectorTile(content: @Composable () -> Unit) {
    Box(Modifier.size(22.dp).background(TroupeTheme.colors.muted, TroupeRadii.LgShape), contentAlignment = Alignment.Center) { content() }
}

/** A count in a tile that does not grow with the text size, so the words are cut to it. */
@Composable
private fun TileWord(text: String, color: Color) {
    Text(text, style = TroupeTheme.typography.caption.copy(fontSize = 10.sp, lineHeight = 12.sp, fontWeight = FontWeight.SemiBold), color = color, maxLines = 1)
}
