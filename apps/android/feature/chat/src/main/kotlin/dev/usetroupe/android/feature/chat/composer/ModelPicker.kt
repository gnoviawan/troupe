package dev.usetroupe.android.feature.chat.composer

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.AgentLogoSpec
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.keycap
import dev.usetroupe.android.core.design.sheet.SheetGroup
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.SheetSearchField
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.core.design.troupeShadow

/** Models whose name or description holds [query], case-insensitive. */
fun filterModels(models: List<ModelChoice>, query: String): List<ModelChoice> {
    val q = query.trim()
    if (q.isEmpty()) return models
    return models.filter { it.name.contains(q, ignoreCase = true) || it.description?.contains(q, ignoreCase = true) == true }
}

/** The pill's spoken label: `{model}. {effort}. {Mode} mode. {agent}` (`AgentModelSelector.tsx:382-389`). */
fun pillDescription(picker: ModelPickerState): String {
    val mode = picker.options.filterIsInstance<AgentOption.Choice>().firstOrNull { it.isMode }?.current
    return listOfNotNull(
        picker.label,
        picker.note ?: picker.effortLabel,
        mode?.let { "${modeChipLabel(it.value, it.name)} mode" },
        picker.agentName,
    ).joinToString(". ")
}

/** The pill shows the mode's icon for any mode but Ask first (chat spec v2 B3). */
fun pillShowsMode(modeId: String?): Boolean = modeId != null && modeId != "default"

/** The effort follows the model name only once a model is known (`AgentModelSelector.tsx:299-301`). */
fun pillEffort(picker: ModelPickerState): String? = picker.effortLabel?.takeIf { picker.modelName != null }

/** The muted words after the label: the [ModelPickerState.note] when set (`→ Agent · next message`), else the effort. */
fun pillTail(picker: ModelPickerState): String? = picker.note ?: pillEffort(picker)

private val ChipShape = RoundedCornerShape(17.dp)
private val OptionShape = RoundedCornerShape(12.dp)

/** The root row that opens the agents that cannot start yet, and that list's title. */
const val MORE_AGENTS = "More agents"

/** Under the "More agents" list: where those agents get set up. */
const val MORE_AGENTS_NOTE = "Set these up or add them in Troupe on the computer."

/** Picks in the model list take effect on the next send (B2). */
const val MODEL_PICK_NOTE = "Picks apply to your next message."

/**
 * A composer chip (`.cmp .tl.pill`): 34dp, radius 17, 8dp sides, gap 6, a 0.5dp edge ring, 14sp
 * `muted-foreground`; the [logo] at 16dp when given, the label (truncates), then a 14dp chevron,
 * or a spinner while [pending]. Pressed fill `foreground` at 6%; the hit area is 48dp tall.
 */
@Composable
internal fun PickerChip(
    label: String,
    description: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    logo: AgentLogoSpec? = null,
    showLogo: Boolean = false,
    enabled: Boolean = true,
    pending: Boolean = false,
) {
    val colors = TroupeTheme.colors
    ChipFrame(description, enabled, onClick, modifier, height = 34.dp) {
        if (showLogo) {
            AgentGlyph(logo = logo, size = 16.dp, tint = if (enabled) colors.foreground.copy(alpha = 0.8f) else colors.disabledForeground)
        }
        Text(
            label,
            style = PillText,
            color = if (enabled) colors.secondaryForeground else colors.disabledForeground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f, fill = false),
        )
        PendingOrChevron(pending, colors.mutedForeground)
    }
}

private val PillText: TextStyle
    @Composable get() = TroupeTheme.typography.row.copy(fontSize = 14.sp, lineHeight = 20.sp)

@Composable
internal fun ChipFrame(
    description: String,
    enabled: Boolean,
    onClick: () -> Unit,
    modifier: Modifier,
    height: Dp,
    content: @Composable RowScope.() -> Unit,
) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val bg by animateColorAsState(
        if (pressed && enabled) colors.foreground.copy(alpha = 0.06f) else colors.foreground.copy(alpha = 0f),
        tween(TroupeDurations.QUICK, easing = TroupeEasing.Out),
        label = "chip",
    )
    Row(
        modifier
            .heightIn(min = 48.dp)
            .clickable(interactionSource = interaction, indication = null, enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = description },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(
            Modifier
                .height(height)
                .background(bg, ChipShape)
                .border(TroupeHairline.Thin, colors.popoverEdge, ChipShape)
                .padding(horizontal = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
            content = content,
        )
    }
}

@Composable
private fun PendingOrChevron(pending: Boolean, tint: Color) {
    if (pending) {
        TroupeSpinner(size = 12.dp, tint = TroupeTheme.colors.mutedForeground)
    } else {
        Icon(TroupeIcons.ChevronDown, contentDescription = null, tint = tint, modifier = Modifier.size(14.dp))
    }
}

/**
 * The chat's agent pill (chat spec v2 `.cmp .tl.pill`; labels as `AgentModelSelector.tsx:235-294`):
 * 36dp, the provider logo at 16dp, the model in `secondary-foreground`, `· {effort}` in
 * `muted-foreground` once a model is known, the mode's icon at 15dp unless the mode is Ask first
 * (`warning` for Bypass), then a 14dp chevron, or a spinner while [ModelPickerState.pending].
 */
@Composable
internal fun ModelPill(picker: ModelPickerState, onClick: () -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val enabled = picker.enabled
    val quiet = if (enabled) colors.mutedForeground else colors.disabledForeground
    ChipFrame(pillDescription(picker), enabled, onClick, modifier, height = 36.dp) {
        AgentGlyph(logo = picker.logo, size = 16.dp, tint = if (enabled) colors.foreground.copy(alpha = 0.8f) else colors.disabledForeground)
        val tail = pillTail(picker)
        LabelThenTail(
            label = {
                Text(
                    picker.label,
                    style = PillText,
                    color = if (enabled) colors.secondaryForeground else colors.disabledForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            },
            tail = tail?.let { words -> { Text("\u00B7 $words", style = PillText, color = quiet, maxLines = 1, softWrap = false, overflow = TextOverflow.Ellipsis) } },
            modifier = Modifier.weight(1f, fill = false),
        )
        val mode = picker.modeId
        if (pillShowsMode(mode)) {
            Icon(
                modeIcon(mode),
                contentDescription = null,
                tint = if (isRiskyMode(mode) && enabled) colors.warning else quiet,
                modifier = Modifier.size(15.dp).testTag("pill-mode"),
            )
        }
        PendingOrChevron(picker.pending, quiet)
    }
}

/** Narrower than this, the tail is left out rather than shown as a lone ellipsis. */
private val TailMin = 28.dp

/**
 * The pill's label, then its muted tail, 6dp apart. The label is measured first, so a narrow pill
 * (Stop and Queue beside it while a turn runs) cuts the tail, never the armed `→ Agent`.
 */
@Composable
private fun LabelThenTail(label: @Composable () -> Unit, tail: (@Composable () -> Unit)?, modifier: Modifier = Modifier) {
    Layout(content = { label(); tail?.invoke() }, modifier = modifier) { measurables, constraints ->
        val loose = constraints.copy(minWidth = 0)
        val labelPlaceable = measurables[0].measure(loose)
        val gap = 6.dp.roundToPx()
        val room = constraints.maxWidth - labelPlaceable.width - gap
        val tailPlaceable = measurables.getOrNull(1)?.takeIf { room >= TailMin.roundToPx() }?.measure(loose.copy(maxWidth = room))
        val width = labelPlaceable.width + (tailPlaceable?.let { gap + it.width } ?: 0)
        val height = maxOf(labelPlaceable.height, tailPlaceable?.height ?: 0)
        layout(width, height) {
            labelPlaceable.placeRelative(0, (height - labelPlaceable.height) / 2)
            tailPlaceable?.placeRelative(labelPlaceable.width + gap, (height - tailPlaceable.height) / 2)
        }
    }
}

private fun ModelPickerState.routeFor(key: String?): ModelSheetRoute? = when {
    key == null -> null
    key == ModelSheetRoute.Models.key -> ModelSheetRoute.Models
    key == ModelSheetRoute.MoreAgents.key -> ModelSheetRoute.MoreAgents
    key.startsWith("option:") -> ModelSheetRoute.Option(key.removePrefix("option:"))
    key.startsWith("confirm:") -> key.removePrefix("confirm:").split("=", limit = 2).let { ModelSheetRoute.ConfirmBypass(it[0], it.getOrElse(1) { "" }) }
    else -> path.lastOrNull()
}

private fun ModelPickerState.optionLabel(optionId: String): String? = options.firstOrNull { it.id == optionId }?.label

/**
 * The agent sheet (chat spec v2 B1-B3), opened from the pill: every agent, then Effort, Mode and
 * the agent's switches. The current agent's row pushes its models (B2), the Mode row pushes the
 * modes (B3), a risky mode pushes its confirm. Pushed views keep the root's height; system back
 * pops one level, then closes.
 */
@Composable
internal fun ModelSheet(picker: ModelPickerState, onEvent: (ModelPickerEvent) -> Unit) {
    val title = when (val top = picker.path.lastOrNull()) {
        null -> "Agent"
        ModelSheetRoute.Models -> "Model"
        ModelSheetRoute.MoreAgents -> MORE_AGENTS
        is ModelSheetRoute.Option -> picker.optionLabel(top.optionId) ?: "Options"
        is ModelSheetRoute.ConfirmBypass -> "Bypass permissions?"
    }
    TroupeMobileSheet(
        visible = picker.sheetOpen,
        onDismissRequest = { onEvent(ModelPickerEvent.Close) },
        title = title,
        path = picker.path.map { it.key },
        onBack = { onEvent(ModelPickerEvent.Back) },
        bodySpacing = 0.dp,
    ) { key ->
        when (val route = picker.routeFor(key)) {
            null -> ModelSheetRoot(picker, onEvent)
            ModelSheetRoute.Models -> ModelsView(picker, onEvent)
            ModelSheetRoute.MoreAgents -> MoreAgentsView(picker, onEvent)
            is ModelSheetRoute.Option -> ChoiceView(picker, route.optionId, onEvent)
            is ModelSheetRoute.ConfirmBypass -> ConfirmBypassView(picker, route, onEvent)
        }
    }
}

@Composable
private fun ModelSheetRoot(picker: ModelPickerState, onEvent: (ModelPickerEvent) -> Unit) {
    val model = pickerSheet(picker)
    SheetGroup(Modifier.testTag("picker-agents")) {
        model.agents.forEach { agent -> AgentRow(picker, agent, onEvent) }
        if (model.more.isNotEmpty()) {
            SheetRow(
                title = MORE_AGENTS,
                icon = TroupeIcons.MoreHorizontal,
                value = model.more.size.toString(),
                chevron = true,
                enabled = picker.enabled,
                onClick = { onEvent(ModelPickerEvent.OpenMoreAgents) },
                modifier = Modifier.testTag("picker-more-agents"),
            )
        }
    }
    model.hint?.let { AgentHintRow(it) }
    model.settings.filterIsInstance<SettingRow.Segmented>().forEach { row ->
        SectionLabel(row.label)
        Segmented(row, picker.enabled, onPick = { value -> picker.choice(row.optionId)?.let { optionPick(it, value) }?.let(onEvent) })
    }
    model.settings.filterIsInstance<SettingRow.Mode>().forEach { row ->
        SheetGroup(label = row.label) {
            SheetRow(
                title = row.valueName ?: "Choose a mode",
                leading = { ModeGlyph(row.value) },
                chevron = true,
                enabled = picker.enabled,
                onClick = { onEvent(ModelPickerEvent.OpenOption(row.optionId)) },
                modifier = Modifier.testTag("picker-mode"),
            )
        }
    }
    val rest = model.settings.filter { it is SettingRow.Toggle || it is SettingRow.Choices }
    if (rest.isNotEmpty()) {
        SheetGroup(label = "Settings") {
            rest.forEach { row ->
                when (row) {
                    is SettingRow.Toggle -> ToggleRow(row, picker.enabled) { onEvent(ModelPickerEvent.ToggleOption(row.optionId, !row.checked)) }
                    is SettingRow.Choices -> SheetRow(
                        title = row.label,
                        value = row.valueName,
                        chevron = true,
                        enabled = picker.enabled,
                        onClick = { onEvent(ModelPickerEvent.OpenOption(row.optionId)) },
                    )
                    else -> Unit
                }
            }
        }
    }
}

/** The agents behind "More agents", one card per group under its name. */
@Composable
private fun MoreAgentsView(picker: ModelPickerState, onEvent: (ModelPickerEvent) -> Unit) {
    pickerSheet(picker).more.groupBy { it.group }.forEach { (group, agents) ->
        SheetGroup(label = group.status) {
            agents.forEach { agent -> AgentRow(picker, agent, onEvent, showStatus = false) }
        }
    }
    Text(
        MORE_AGENTS_NOTE,
        style = TroupeTheme.typography.sheetRowSubtitle,
        color = TroupeTheme.colors.mutedForeground,
        modifier = Modifier.padding(horizontal = 4.dp, vertical = 8.dp),
    )
}

private fun ModelPickerState.choice(optionId: String): AgentOption.Choice? =
    options.firstOrNull { it.id == optionId } as? AgentOption.Choice

/**
 * One agent (B1): the logo, else a letter tile; the current agent has the 10% fill, its model and
 * a chevron to the model list. An agent that cannot start says so and dims its logo.
 */
@Composable
private fun AgentRow(picker: ModelPickerState, agent: AgentChoice, onEvent: (ModelPickerEvent) -> Unit, showStatus: Boolean = true) {
    val current = agent.id == picker.agentId
    val ready = agent.group == AgentGroup.Ready
    SheetRow(
        title = agent.name,
        subtitle = agent.group.status.takeIf { showStatus },
        leading = { Box(Modifier.alpha(if (ready) 1f else 0.45f)) { EntryGlyph(agent.name, agent.logo, size = 18.dp) } },
        value = if (current && ready) picker.label else null,
        chevron = current && ready,
        selected = current,
        enabled = picker.enabled,
        onClick = when {
            !current -> ({ onEvent(ModelPickerEvent.PickAgent(agent.id)) })
            ready -> ({ onEvent(ModelPickerEvent.OpenModels) })
            else -> null
        },
        modifier = Modifier.testTag("picker-agent-${agent.id}"),
    )
}

@Composable
private fun ModeGlyph(modeId: String?) {
    val colors = TroupeTheme.colors
    Icon(
        modeIcon(modeId),
        contentDescription = null,
        tint = if (isRiskyMode(modeId)) colors.warning else colors.mutedForeground,
        modifier = Modifier.size(18.dp),
    )
}

/** A section label outside a group card: as `SheetGroup`'s, 28dp bottom-aligned, muted. */
@Composable
private fun SectionLabel(text: String) {
    Box(Modifier.fillMaxWidth().height(28.dp).padding(start = 4.dp, end = 4.dp, bottom = 4.dp), contentAlignment = Alignment.BottomStart) {
        Text(
            text,
            style = TroupeTheme.typography.sheetRowSubtitle,
            color = TroupeTheme.colors.mutedForeground,
            modifier = Modifier.semantics { heading() },
        )
    }
}

/** `.c-hint`: a `muted` radius-12 band, 14/18 `muted-foreground`, under the agent list. */
@Composable
private fun AgentHintRow(text: String) {
    Text(
        text,
        style = TroupeTheme.typography.row.copy(fontSize = 14.sp, lineHeight = 18.sp),
        color = TroupeTheme.colors.mutedForeground,
        modifier = Modifier
            .fillMaxWidth()
            .padding(top = 8.dp)
            .background(TroupeTheme.colors.muted, OptionShape)
            .padding(horizontal = 12.dp, vertical = 10.dp)
            .testTag("picker-agent-hint"),
    )
}

/** A muted note under a list. */
@Composable
private fun Note(text: String) {
    Text(
        text,
        style = TroupeTheme.typography.row.copy(fontSize = 14.sp, lineHeight = 18.sp),
        color = TroupeTheme.colors.mutedForeground,
        modifier = Modifier.fillMaxWidth().padding(horizontal = 4.dp, vertical = 10.dp),
    )
}

/** `ListMessage`: 64dp min, padding 12 / 6, the title in `foreground`, the detail muted. */
@Composable
private fun ListMessage(title: String, detail: String? = null) {
    val colors = TroupeTheme.colors
    Column(
        Modifier.fillMaxWidth().heightIn(min = 64.dp).padding(horizontal = 12.dp, vertical = 6.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp, Alignment.CenterVertically),
    ) {
        Text(title, style = TroupeTheme.typography.row, color = colors.foreground)
        detail?.let { Text(it, style = TroupeTheme.typography.row.copy(fontSize = 14.sp, lineHeight = 18.sp), color = colors.mutedForeground) }
    }
}

/** A 28dp status line with a 14dp spinner, then three 60dp skeleton rows. */
@Composable
private fun LoadingList(title: String) {
    val colors = TroupeTheme.colors
    Row(
        Modifier.fillMaxWidth().height(28.dp).padding(horizontal = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        TroupeSpinner(size = 14.dp)
        Text(title, style = TroupeTheme.typography.row.copy(fontSize = 14.sp, lineHeight = 18.sp), color = colors.mutedForeground)
    }
    repeat(3) { row ->
        Column(Modifier.fillMaxWidth().height(60.dp).padding(horizontal = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterVertically)) {
            Box(Modifier.size(if (row % 2 == 1) 80.dp else 112.dp, 12.dp).background(colors.skeleton, TroupeRadii.SmShape))
            Box(Modifier.size(if (row % 2 == 1) 160.dp else 192.dp, 10.dp).background(colors.skeleton, TroupeRadii.SmShape))
        }
    }
}

/** The failed card: `muted` with `shadow-control`, centred title and detail, 44dp actions, the last one raised. */
@Composable
private fun FailedCard(list: ModelListState.Failed, enabled: Boolean, onEvent: (ModelPickerEvent) -> Unit) {
    val colors = TroupeTheme.colors
    Column(
        Modifier
            .fillMaxWidth()
            .troupeShadow(TroupeTheme.shadows.control, TroupeRadii.XlShape, fill = colors.muted)
            .padding(start = 16.dp, end = 16.dp, top = 24.dp, bottom = 16.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Text(list.title, style = TroupeTheme.typography.sheetRowTitle, color = colors.foreground, textAlign = TextAlign.Center)
        list.detail?.let {
            Text(it, style = TroupeTheme.typography.row, color = colors.mutedForeground, textAlign = TextAlign.Center)
        }
        Row(Modifier.fillMaxWidth().padding(top = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            list.actions.forEachIndexed { i, label ->
                val raised = i == list.actions.lastIndex
                ComposerButton(
                    onClick = { onEvent(ModelPickerEvent.ListAction(label)) },
                    style = if (raised) ComposerButtonStyle.Secondary else ComposerButtonStyle.Ghost,
                    fill = if (raised) colors.popover else null,
                    shape = ControlShape,
                    horizontalPadding = 16.dp,
                    enabled = enabled,
                    modifier = Modifier.weight(1f),
                ) { ButtonLabel(label) }
            }
        }
    }
}

/** B2: search on top, the agent's models as two-line rows, the current one filled, no tick. */
@Composable
private fun ModelsView(picker: ModelPickerState, onEvent: (ModelPickerEvent) -> Unit) {
    when (val list = picker.models) {
        is ModelListState.Loading -> LoadingList(list.title)
        is ModelListState.Failed -> FailedCard(list, picker.enabled, onEvent)
        ModelListState.NoChoice -> ListMessage("${picker.agentName} gives no model choice.")
        ModelListState.UntilStart -> ListMessage("Starts on ${picker.agentName}'s default model.", "Switch models once the chat is going.")
        is ModelListState.Loaded -> {
            SheetSearchField(
                value = picker.query,
                onValueChange = { onEvent(ModelPickerEvent.QueryChanged(it)) },
                placeholder = "Search models",
                label = "Search models",
                modifier = Modifier.padding(bottom = 4.dp).testTag("picker-search"),
            )
            val shown = filterModels(list.models, picker.query)
            if (shown.isEmpty()) {
                ListMessage("No models match.", "Try another name.")
            } else {
                SheetGroup(label = picker.agentName) {
                    shown.forEach { model ->
                        SheetRow(
                            title = model.name,
                            subtitle = model.description,
                            selected = model.id == list.currentModelId,
                            enabled = picker.enabled,
                            onClick = { onEvent(ModelPickerEvent.SelectModel(model.id)) },
                        )
                    }
                }
            }
            list.staleError?.let { Note("$it. These models are from the last session.") }
            Note(MODEL_PICK_NOTE)
        }
    }
}

/** A sheet row with a switch: 48dp, the label filling the row (`.c-set`). */
@Composable
private fun ToggleRow(row: SettingRow.Toggle, enabled: Boolean, onToggle: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(interactionSource = null, indication = null, enabled = enabled, role = Role.Switch, onClick = onToggle)
            .switchSemantics(row.checked, row.label)
            .heightIn(min = 48.dp)
            .padding(start = 14.dp, end = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            row.label,
            style = TroupeTheme.typography.sheetRowTitle,
            color = TroupeTheme.colors.foreground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        IosSwitch(row.checked, enabled = enabled)
    }
}

/**
 * `.seg2`, the keycap segment: a `muted` radius-12 track, padding 3, gap 2; 40dp segments, radius
 * 9, medium `muted-foreground`, the picked one on the keycap in `foreground`.
 */
@Composable
private fun Segmented(row: SettingRow.Segmented, enabled: Boolean, onPick: (String) -> Unit) {
    val colors = TroupeTheme.colors
    val segmentShape = RoundedCornerShape(9.dp)
    Row(
        Modifier
            .fillMaxWidth()
            .background(colors.muted, OptionShape)
            .padding(3.dp)
            .semantics { contentDescription = row.label }
            .testTag("picker-segment-${row.optionId}"),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        row.segments.forEach { segment ->
            val on = segment.value == row.value
            val live = enabled && segment.enabled
            Box(
                Modifier
                    .weight(1f)
                    .height(40.dp)
                    .then(if (on) Modifier.keycap(segmentShape) else Modifier)
                    .clickable(interactionSource = null, indication = null, enabled = live, role = Role.RadioButton) { onPick(segment.value) }
                    .semantics {
                        selected = on
                        contentDescription = segment.label
                    },
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    segment.label,
                    style = TroupeTheme.typography.row.copy(fontSize = 15.sp, lineHeight = 20.sp, fontWeight = FontWeight.Medium),
                    color = when {
                        !live -> colors.disabledForeground
                        on -> colors.foreground
                        else -> colors.mutedForeground
                    },
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.padding(horizontal = 4.dp),
                )
            }
        }
    }
}

/** The confirm before a risky mode: what it does, then `Turn on` (the one primary) and `Cancel`. */
@Composable
private fun ConfirmBypassView(picker: ModelPickerState, route: ModelSheetRoute.ConfirmBypass, onEvent: (ModelPickerEvent) -> Unit) {
    val choice = picker.choice(route.optionId)?.choices?.firstOrNull { it.value == route.value }
    val colors = TroupeTheme.colors
    Column(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Text(
            "${picker.agentName} will run commands and edit files without asking you first. Turn it on only for work you trust.",
            style = TroupeTheme.typography.row,
            color = colors.foreground,
        )
        choice?.description?.let { Text(it, style = TroupeTheme.typography.row.copy(fontSize = 14.sp, lineHeight = 18.sp), color = colors.mutedForeground) }
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            ComposerButton(
                onClick = { onEvent(ModelPickerEvent.SetOption(route.optionId, route.value)) },
                enabled = picker.enabled,
                modifier = Modifier.fillMaxWidth().testTag("picker-bypass-confirm"),
            ) { ButtonLabel("Turn on ${choice?.name ?: "Bypass permissions"}") }
            ComposerButton(
                onClick = { onEvent(ModelPickerEvent.Back) },
                style = ComposerButtonStyle.Ghost,
                modifier = Modifier.fillMaxWidth(),
            ) { ButtonLabel("Cancel") }
        }
    }
}

/**
 * B3 for the mode (every mode the host lists, two-line rows with their icon; Bypass keeps the
 * warning icon and asks first), or the full list of a long option. A tap applies and pops back.
 */
@Composable
private fun ChoiceView(picker: ModelPickerState, optionId: String, onEvent: (ModelPickerEvent) -> Unit) {
    val option = picker.choice(optionId) ?: return
    SheetGroup {
        option.choices.forEach { choice ->
            SheetRow(
                title = if (option.isMode) modeChipLabel(choice.value, choice.name) else choice.name,
                subtitle = choice.description,
                leading = if (option.isMode) {
                    { ModeGlyph(choice.value) }
                } else {
                    null
                },
                selected = choice.value == option.value,
                enabled = picker.enabled && !choice.unavailable,
                onClick = { onEvent(optionPick(option, choice.value) ?: ModelPickerEvent.Back) },
                modifier = Modifier.testTag("picker-choice-${choice.value}"),
            )
        }
    }
}
