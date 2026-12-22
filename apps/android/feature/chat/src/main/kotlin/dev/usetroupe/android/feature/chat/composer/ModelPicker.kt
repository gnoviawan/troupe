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
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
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
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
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
import dev.usetroupe.android.core.design.fadeEnd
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

fun filterAgents(agents: List<AgentChoice>, query: String): List<AgentChoice> {
    val q = query.trim()
    return if (q.isEmpty()) agents else agents.filter { it.name.contains(q, ignoreCase = true) }
}

/** `1 model` / `{n} models` (`MobileProviderList.tsx:19`). */
fun modelCountLabel(count: Int): String = "$count ${if (count == 1) "model" else "models"}"

/** The chip's spoken label: `{model}. {effort}. {Mode} mode. {agent}` (`AgentModelSelector.tsx:382-389`). */
fun pillDescription(picker: ModelPickerState): String {
    val mode = picker.options.filterIsInstance<AgentOption.Choice>().firstOrNull { it.isMode }?.current
    return listOfNotNull(
        picker.label,
        picker.effortLabel,
        mode?.let { "${modeChipLabel(it.value, it.name)} mode" },
        picker.agentName,
    ).joinToString(". ")
}

private val ChipShape = RoundedCornerShape(17.dp)
private val OptionShape = RoundedCornerShape(12.dp)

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
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val bg by animateColorAsState(
        if (pressed && enabled) colors.foreground.copy(alpha = 0.06f) else colors.foreground.copy(alpha = 0f),
        tween(TroupeDurations.QUICK, easing = TroupeEasing.Out),
        label = "chip",
    )
    val ink = if (enabled) colors.secondaryForeground else colors.disabledForeground
    Row(
        modifier
            .heightIn(min = 48.dp)
            .clickable(interactionSource = interaction, indication = null, enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = description },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(
            Modifier
                .height(34.dp)
                .background(bg, ChipShape)
                .border(TroupeHairline.Thin, colors.popoverEdge, ChipShape)
                .padding(horizontal = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (showLogo) {
                AgentGlyph(logo = logo, size = 16.dp, tint = if (enabled) colors.foreground.copy(alpha = 0.8f) else colors.disabledForeground)
            }
            Text(
                label,
                style = TroupeTheme.typography.row.copy(fontSize = 14.sp, lineHeight = 20.sp),
                color = ink,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
            if (pending) {
                TroupeSpinner(size = 12.dp, tint = colors.mutedForeground)
            } else {
                Icon(TroupeIcons.ChevronDown, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
            }
        }
    }
}

/**
 * The chat's model pill under the composer (approved chat spec v2, `mockup-chat-v2` `.cmp .tl.pill`;
 * labels as the web client's `AgentModelSelector.tsx:235-294`): a 36dp chip, radius 17, 8dp sides,
 * gap 6, a 0.5dp edge ring; the agent's logo at 16dp, the model in `secondary-foreground`, then
 * `· {effort}` in `muted-foreground` only when a model is known, the mode's icon at 15dp only when
 * the mode is not Ask first (`warning` for a bypass mode), and a 14dp chevron, or a spinner while
 * [ModelPickerState.pending]. The label is the model's name, else the agent's
 * ([ModelPickerState.label]). Pressed fill `foreground` at 6%; the hit area is 48dp tall.
 */
@Composable
internal fun ModelPill(picker: ModelPickerState, onClick: () -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val enabled = picker.enabled
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val bg by animateColorAsState(
        if (pressed && enabled) colors.foreground.copy(alpha = 0.06f) else colors.foreground.copy(alpha = 0f),
        tween(TroupeDurations.QUICK, easing = TroupeEasing.Out),
        label = "pill",
    )
    val ink = if (enabled) colors.secondaryForeground else colors.disabledForeground
    val quiet = if (enabled) colors.mutedForeground else colors.disabledForeground
    val text = TroupeTheme.typography.row.copy(fontSize = 14.sp, lineHeight = 20.sp)
    Row(
        modifier
            .heightIn(min = 48.dp)
            .clickable(interactionSource = interaction, indication = null, enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = pillDescription(picker) },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(
            Modifier
                .height(36.dp)
                .background(bg, ChipShape)
                .border(TroupeHairline.Thin, colors.popoverEdge, ChipShape)
                .padding(horizontal = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            AgentGlyph(logo = picker.logo, size = 16.dp, tint = if (enabled) colors.foreground.copy(alpha = 0.8f) else colors.disabledForeground)
            Text(picker.label, style = text, color = ink, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
            val effort = picker.effortLabel?.takeIf { picker.modelName != null }
            if (effort != null) Text("\u00B7 $effort", style = text, color = quiet, maxLines = 1)
            val mode = picker.modeId?.takeIf { it != "default" }
            if (mode != null) {
                val danger = modeRisk(mode) == ModeRisk.Danger
                Icon(
                    modeIcon(mode),
                    contentDescription = null,
                    tint = if (danger && enabled) colors.warning else quiet,
                    modifier = Modifier.size(15.dp).testTag("pill-mode"),
                )
            }
            if (picker.pending) {
                TroupeSpinner(size = 12.dp, tint = colors.mutedForeground)
            } else {
                Icon(TroupeIcons.ChevronDown, contentDescription = null, tint = quiet, modifier = Modifier.size(14.dp))
            }
        }
    }
}

private fun ModelPickerState.routeFor(key: String?): ModelSheetRoute? = when {
    key == null -> null
    key == ModelSheetRoute.Providers.key -> ModelSheetRoute.Providers
    key.startsWith("option:") -> ModelSheetRoute.Option(key.removePrefix("option:"))
    key.startsWith("confirm:") -> key.removePrefix("confirm:").split("=", limit = 2).let { ModelSheetRoute.ConfirmBypass(it[0], it.getOrElse(1) { "" }) }
    else -> path.lastOrNull()
}

private fun ModelPickerState.optionLabel(optionId: String): String? = options.firstOrNull { it.id == optionId }?.label

/**
 * The agent and model sheet (`c-agent-picker`), opened from either composer chip: the agent
 * row, the model list, then Settings. `More agents` pushes the full agent list; a long option
 * pushes its choice list; a risky mode pushes its confirm. System back pops one level, then closes.
 */
@Composable
internal fun ModelSheet(picker: ModelPickerState, onEvent: (ModelPickerEvent) -> Unit) {
    val title = when (val top = picker.path.lastOrNull()) {
        null -> "Agent"
        ModelSheetRoute.Providers -> "Agents"
        is ModelSheetRoute.Option -> picker.optionLabel(top.optionId) ?: "Options"
        is ModelSheetRoute.ConfirmBypass -> "Bypass permissions?"
    }
    TroupeMobileSheet(
        visible = picker.sheetOpen,
        onDismissRequest = { onEvent(ModelPickerEvent.Close) },
        title = title,
        path = picker.path.map { it.key },
        onBack = { onEvent(ModelPickerEvent.Back) },
        bodyPadding = PaddingValues(start = 8.dp, end = 8.dp, top = 4.dp),
        bodySpacing = 0.dp,
    ) { key ->
        when (val route = picker.routeFor(key)) {
            null -> ModelSheetRoot(picker, onEvent)
            ModelSheetRoute.Providers -> Inset { ProvidersView(picker, onEvent) }
            is ModelSheetRoute.Option -> Inset { ChoiceView(picker, route.optionId, onEvent) }
            is ModelSheetRoute.ConfirmBypass -> Inset { ConfirmBypassView(picker, route, onEvent) }
        }
    }
}

/** Pushed views keep the grouped-sheet inset (12dp sides, 8dp between groups). */
@Composable
private fun Inset(content: @Composable () -> Unit) {
    Column(Modifier.fillMaxWidth().padding(horizontal = 4.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) { content() }
}

@Composable
private fun ModelSheetRoot(picker: ModelPickerState, onEvent: (ModelPickerEvent) -> Unit) {
    val model = pickerSheet(picker)
    AgentTiles(model.agents, picker.enabled, onEvent)
    model.hint?.let { AgentHintRow(it) }
    // An agent that cannot start has no default model to promise; its hint says what to do.
    if (model.hint != null && picker.models == ModelListState.UntilStart) return
    SectionLabel("Model")
    if (model.showSearch) {
        SheetSearchField(
            value = picker.query,
            onValueChange = { onEvent(ModelPickerEvent.QueryChanged(it)) },
            placeholder = "Search models…",
            label = "Search models",
            modifier = Modifier.padding(start = 4.dp, end = 4.dp, bottom = 8.dp).testTag("picker-search"),
        )
    }
    when (val list = picker.models) {
        is ModelListState.Loading -> LoadingList(list.title)
        is ModelListState.Failed -> FailedCard(list, picker.enabled, onEvent)
        ModelListState.NoChoice -> ListMessage("${picker.viewingName} gives no model choice.")
        ModelListState.UntilStart -> ListMessage("Starts on ${picker.viewingName}'s default model.", "Switch models once the chat is going.")
        is ModelListState.Loaded -> ModelList(picker, list, onEvent)
    }
    if (model.settings.isNotEmpty()) {
        SectionLabel("Settings")
        model.settings.forEach { SettingRowView(it, picker, onEvent) }
    }
}

/** `.sh`: 13/18 medium `muted-foreground`, 12dp sides past the 8dp body inset, 12dp above. */
@Composable
private fun SectionLabel(text: String) {
    Text(
        text,
        style = TroupeTheme.typography.row.copy(fontSize = 13.sp, lineHeight = 18.sp, fontWeight = FontWeight.Medium),
        color = TroupeTheme.colors.mutedForeground,
        modifier = Modifier.fillMaxWidth().padding(start = 12.dp, end = 12.dp, top = 12.dp, bottom = 6.dp),
    )
}

/** `.c-agents`: four equal columns, gap 6, 4dp past the body inset. */
@Composable
private fun AgentTiles(row: AgentRow, enabled: Boolean, onEvent: (ModelPickerEvent) -> Unit) {
    Row(
        Modifier.fillMaxWidth().padding(start = 4.dp, end = 4.dp, bottom = 8.dp).testTag("picker-agents"),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        row.tiles.forEach { tile ->
            AgentTileView(
                name = tile.agent.name,
                current = tile.current,
                enabled = enabled,
                description = buildString {
                    append(tile.agent.name)
                    if (tile.needsInstall) append(", not installed")
                    if (tile.agent.group == AgentGroup.Setup) append(", needs setup")
                },
                onClick = { onEvent(ModelPickerEvent.PickAgent(tile.agent.id)) },
                modifier = Modifier.weight(1f),
            ) {
                Box(Modifier.alpha(if (tile.needsInstall) 0.45f else 1f)) { EntryGlyph(tile.agent.name, tile.agent.logo, size = 24.dp) }
                if (tile.needsInstall) DownloadBadge()
            }
        }
        if (row.more) {
            AgentTileView(
                name = "More",
                current = false,
                enabled = enabled,
                description = "More agents",
                onClick = { onEvent(ModelPickerEvent.OpenProviders) },
                modifier = Modifier.weight(1f),
            ) {
                Icon(TroupeIcons.MoreHorizontal, contentDescription = null, tint = TroupeTheme.colors.mutedForeground, modifier = Modifier.size(22.dp))
            }
        }
        repeat(AGENT_TILE_COLUMNS - row.tiles.size - if (row.more) 1 else 0) { Box(Modifier.weight(1f)) }
    }
}

/**
 * `.c-agt`: padding 10 / 9, radius 14, a 40dp radius-11 `muted` tile with an edge ring, the
 * name 12/16 medium. The current agent has the keycap fill and ring; no tick.
 */
@Composable
private fun AgentTileView(
    name: String,
    current: Boolean,
    enabled: Boolean,
    description: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    glyph: @Composable () -> Unit,
) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(14.dp)
    val tile = RoundedCornerShape(11.dp)
    Column(
        modifier
            .then(if (current) Modifier.keycap(shape).border(TroupeHairline.Thin, colors.popoverEdge, shape) else Modifier)
            .clickable(interactionSource = null, indication = null, enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics {
                contentDescription = description
                selected = current
            }
            .padding(top = 10.dp, bottom = 9.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Box(
            Modifier.size(40.dp).background(colors.muted, tile).border(TroupeHairline.Thin, colors.popoverEdge, tile),
            contentAlignment = Alignment.Center,
        ) { glyph() }
        Text(
            name,
            style = TroupeTheme.typography.row.copy(fontSize = 12.sp, lineHeight = 16.sp, fontWeight = FontWeight.Medium),
            color = if (current) colors.foreground else colors.secondaryForeground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.padding(horizontal = 4.dp),
        )
    }
}

/** `.dl`: a 20dp `popover` disc with an edge ring at the tile's bottom-right, a 12dp download glyph. */
@Composable
private fun DownloadBadge() {
    val colors = TroupeTheme.colors
    Box(
        Modifier
            .offset(x = 15.dp, y = 15.dp)
            .size(20.dp)
            .background(colors.popover, TroupeRadii.Full)
            .border(TroupeHairline.Thin, colors.popoverEdge, TroupeRadii.Full),
        contentAlignment = Alignment.Center,
    ) {
        Icon(TroupeIcons.Download, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(12.dp))
    }
}

/** `.c-hint`: a `muted` radius-12 band, 13/18 `muted-foreground`, 8dp past the body inset. */
@Composable
private fun AgentHintRow(text: String) {
    Text(
        text,
        style = TroupeTheme.typography.row.copy(fontSize = 13.sp, lineHeight = 18.sp),
        color = TroupeTheme.colors.mutedForeground,
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 8.dp)
            .background(TroupeTheme.colors.muted, OptionShape)
            .padding(horizontal = 12.dp, vertical = 10.dp)
            .testTag("picker-agent-hint"),
    )
}

/** `ListMessage`: 64dp min, padding 12 / 6, the title in `foreground`, the detail muted. */
@Composable
private fun ListMessage(title: String, detail: String? = null, loading: Boolean = false) {
    val colors = TroupeTheme.colors
    Column(
        Modifier.fillMaxWidth().heightIn(min = 64.dp).padding(horizontal = 12.dp, vertical = 6.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp, Alignment.CenterVertically),
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
            if (loading) TroupeSpinner(size = 14.dp)
            Text(title, style = TroupeTheme.typography.row, color = colors.foreground)
        }
        detail?.let { Text(it, style = TroupeTheme.typography.row.copy(fontSize = 13.sp, lineHeight = 18.sp), color = colors.mutedForeground) }
    }
}

/** A 28dp status line with a 14dp spinner, then three 54dp skeleton rows. */
@Composable
private fun LoadingList(title: String) {
    val colors = TroupeTheme.colors
    Row(
        Modifier.fillMaxWidth().height(28.dp).padding(horizontal = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        TroupeSpinner(size = 14.dp)
        Text(title, style = TroupeTheme.typography.row.copy(fontSize = 13.sp, lineHeight = 18.sp), color = colors.mutedForeground)
    }
    repeat(3) { row ->
        Column(Modifier.fillMaxWidth().height(54.dp).padding(horizontal = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterVertically)) {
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
            .padding(horizontal = 4.dp)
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

/** One pick-one list: each model once, the current one shown by its fill alone. */
@Composable
private fun ModelList(picker: ModelPickerState, list: ModelListState.Loaded, onEvent: (ModelPickerEvent) -> Unit) {
    val shown = filterModels(list.models, picker.query)
    if (picker.query.isNotBlank() && shown.isEmpty()) {
        ListMessage("No models match.", "Try another name.")
        return
    }
    shown.forEach { model ->
        OptionRow(
            title = model.name,
            subtitle = model.description,
            selected = model.id == list.currentModelId,
            enabled = picker.enabled,
            onClick = { onEvent(ModelPickerEvent.SelectModel(model.id)) },
        )
    }
    list.staleError?.let { ListMessage("$it. These models are from the last session.") }
}

/**
 * `.c-opt`: 54dp min, padding 7 / 12, radius 12; the title 15/21 medium, the description 13/18
 * muted. Picked or pressed: `foreground` at 10%, no tick.
 */
@Composable
private fun OptionRow(title: String, subtitle: String?, selected: Boolean, enabled: Boolean, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val fill by animateColorAsState(
        if (selected || (pressed && enabled)) colors.foreground.copy(alpha = 0.10f) else colors.foreground.copy(alpha = 0f),
        tween(TroupeDurations.QUICK, easing = TroupeEasing.Out),
        label = "option-fill",
    )
    Column(
        Modifier
            .fillMaxWidth()
            .background(fill, OptionShape)
            .clickable(interactionSource = interaction, indication = null, enabled = enabled, role = Role.RadioButton, onClick = onClick)
            .semantics { this.selected = selected }
            .heightIn(min = 54.dp)
            .padding(horizontal = 12.dp, vertical = 7.dp),
        verticalArrangement = Arrangement.Center,
    ) {
        FadingText(title, TroupeTheme.typography.row.copy(lineHeight = 21.sp, fontWeight = FontWeight.Medium), if (enabled) colors.foreground else colors.disabledForeground)
        subtitle?.let { FadingText(it, TroupeTheme.typography.row.copy(fontSize = 13.sp, lineHeight = 18.sp), colors.mutedForeground) }
    }
}

@Composable
private fun FadingText(text: String, style: TextStyle, color: Color) {
    Text(text, style = style, color = color, maxLines = 1, softWrap = false, overflow = TextOverflow.Clip, modifier = Modifier.fillMaxWidth().fadeEnd())
}

@Composable
private fun SettingRowView(row: SettingRow, picker: ModelPickerState, onEvent: (ModelPickerEvent) -> Unit) {
    val option = picker.options.firstOrNull { it.id == row.optionId } as? AgentOption.Choice
    val pick: (String) -> Unit = { value -> option?.let { optionPick(it, value) }?.let(onEvent) }
    when (row) {
        is SettingRow.Segmented -> if (row.inline) {
            SettingLine(row.label) {
                Segmented(row, picker.enabled, compact = true, onPick = pick, modifier = Modifier.width(208.dp))
            }
        } else {
            Segmented(row, picker.enabled, compact = false, onPick = pick, modifier = Modifier.padding(start = 8.dp, end = 8.dp, top = 2.dp, bottom = 6.dp))
        }
        is SettingRow.Bypass -> BypassRow(row, picker.enabled) {
            if (!row.on) onEvent(ModelPickerEvent.RequestBypass(row.optionId, row.value))
        }
        is SettingRow.Toggle -> SettingLine(
            row.label,
            modifier = Modifier
                .clickable(interactionSource = null, indication = null, enabled = picker.enabled, role = Role.Switch) {
                    onEvent(ModelPickerEvent.ToggleOption(row.optionId, !row.checked))
                }
                .switchSemantics(row.checked, row.label),
        ) { IosSwitch(row.checked, enabled = picker.enabled) }
        is SettingRow.Choices -> SettingLine(
            row.label,
            modifier = Modifier.clickable(interactionSource = null, indication = null, enabled = picker.enabled, role = Role.Button) {
                onEvent(ModelPickerEvent.OpenOption(row.optionId))
            },
        ) {
            row.valueName?.let {
                Text(it, style = TroupeTheme.typography.row, color = TroupeTheme.colors.mutedForeground, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.widthIn(max = 180.dp))
            }
            Icon(TroupeIcons.ChevronRight, contentDescription = null, tint = TroupeTheme.colors.mutedForeground, modifier = Modifier.size(14.dp))
        }
    }
}

/** `.c-set`: 48dp min, 12dp past the body inset, the label 15sp filling the row, then [trailing]. */
@Composable
private fun SettingLine(label: String, modifier: Modifier = Modifier, trailing: @Composable RowScope.() -> Unit) {
    Row(
        modifier.fillMaxWidth().heightIn(min = 48.dp).padding(horizontal = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, style = TroupeTheme.typography.row, color = TroupeTheme.colors.foreground, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        trailing()
    }
}

/**
 * `.seg2`: a `muted` radius-12 track, padding 3, gap 2; segments radius 9, medium
 * `muted-foreground`, the picked one on the keycap in `foreground`. [compact] is the inline
 * size (32dp, 13sp); otherwise 34dp, 14sp. Each segment keeps a 48dp hit area.
 */
@Composable
private fun Segmented(row: SettingRow.Segmented, enabled: Boolean, compact: Boolean, onPick: (String) -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val segmentShape = RoundedCornerShape(9.dp)
    Row(
        modifier
            .fillMaxWidth()
            .background(colors.muted, OptionShape)
            .padding(3.dp)
            .semantics { contentDescription = row.label },
        horizontalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        row.segments.forEach { segment ->
            val on = segment.value == row.value
            val live = enabled && segment.enabled
            Box(
                Modifier
                    .weight(1f)
                    .height(if (compact) 32.dp else 34.dp)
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
                    style = TroupeTheme.typography.row.copy(
                        fontSize = if (compact) 13.sp else 14.sp,
                        lineHeight = 18.sp,
                        fontWeight = FontWeight.Medium,
                    ),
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

/**
 * `.c-byp`: 44dp, radius 12, an edge ring, padding 0 / 12, gap 10; the shield, the mode's name
 * 14 medium, then a warning dot and `Risky`. While the mode is on, the row has the 10% fill.
 */
@Composable
private fun BypassRow(row: SettingRow.Bypass, enabled: Boolean, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 8.dp, vertical = 2.dp)
            .heightIn(min = 48.dp)
            .background(if (row.on) colors.foreground.copy(alpha = 0.10f) else Color.Transparent, OptionShape)
            .border(TroupeHairline.Thin, colors.popoverEdge, OptionShape)
            .clickable(interactionSource = null, indication = null, enabled = enabled, role = Role.RadioButton, onClick = onClick)
            .semantics {
                contentDescription = "${row.label}, risky"
                selected = row.on
            }
            .padding(horizontal = 12.dp)
            .testTag("picker-bypass"),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TroupeIcons.ShieldAlert, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(17.dp))
        Text(
            row.label,
            style = TroupeTheme.typography.row.copy(fontSize = 14.sp, lineHeight = 20.sp, fontWeight = FontWeight.Medium),
            color = colors.secondaryForeground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        Row(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(6.dp).background(colors.warning, TroupeRadii.Full))
            Text("Risky", style = TroupeTheme.typography.row.copy(fontSize = 13.sp, lineHeight = 18.sp, fontWeight = FontWeight.Medium), color = colors.warning)
        }
    }
}

/** The confirm before a risky mode: what it does, then `Turn on` (the one primary) and `Cancel`. */
@Composable
private fun ConfirmBypassView(picker: ModelPickerState, route: ModelSheetRoute.ConfirmBypass, onEvent: (ModelPickerEvent) -> Unit) {
    val option = picker.options.firstOrNull { it.id == route.optionId } as? AgentOption.Choice
    val choice = option?.choices?.firstOrNull { it.value == route.value }
    val colors = TroupeTheme.colors
    Column(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Text(
            "${picker.agentName} will run commands and edit files without asking you first. Turn it on only for work you trust.",
            style = TroupeTheme.typography.row,
            color = colors.foreground,
        )
        choice?.description?.let { Text(it, style = TroupeTheme.typography.row.copy(fontSize = 13.sp, lineHeight = 18.sp), color = colors.mutedForeground) }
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

/** A radio list for one option; a tap applies the choice and pops back. A mode list leaves risky modes to their own row. */
@Composable
private fun ChoiceView(picker: ModelPickerState, optionId: String, onEvent: (ModelPickerEvent) -> Unit) {
    val option = picker.options.firstOrNull { it.id == optionId } as? AgentOption.Choice ?: return
    SheetGroup {
        option.choices.filter { !option.isMode || !isRiskyMode(it.value) }.forEach { choice ->
            SheetRow(
                title = if (option.isMode) modeChipLabel(choice.value, choice.name) else choice.name,
                subtitle = choice.description,
                icon = if (option.isMode) modeIcon(choice.value) else null,
                selected = choice.value == option.value,
                enabled = picker.enabled && !choice.unavailable,
                onClick = { onEvent(optionPick(option, choice.value) ?: ModelPickerEvent.Back) },
            )
        }
    }
}

/** `More agents`: search, then Ready / Needs setup / Install groups (`MobileProviderList.tsx`). */
@Composable
private fun ProvidersView(picker: ModelPickerState, onEvent: (ModelPickerEvent) -> Unit) {
    SheetSearchField(
        value = picker.providerQuery,
        onValueChange = { onEvent(ModelPickerEvent.ProviderQueryChanged(it)) },
        placeholder = "Search agents…",
        label = "Search agents",
    )
    val shown = filterAgents(picker.agents, picker.providerQuery)
    if (shown.isEmpty()) {
        ListMessage("No agents match.", "Try another name.")
        return
    }
    AgentGroup.entries.forEach { group ->
        val rows = shown.filter { it.group == group }
        if (rows.isEmpty()) return@forEach
        SheetGroup(label = group.label) {
            rows.forEach { agent ->
                SheetRow(
                    title = agent.name,
                    subtitle = if (group == AgentGroup.Ready) agent.modelCount?.let(::modelCountLabel) else null,
                    leading = { EntryGlyph(agent.name, agent.logo) },
                    value = agent.badge,
                    selected = agent.id == picker.viewingAgentId,
                    enabled = picker.enabled,
                    onClick = { onEvent(ModelPickerEvent.PickAgent(agent.id)) },
                )
            }
        }
    }
}

