package dev.usetroupe.android.feature.chat.composer

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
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
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.fadeEnd
import dev.usetroupe.android.core.design.sheet.SheetGroup
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.SheetSearchField
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.core.design.troupeShadow

/** The search field shows with 2+ agents, more than 12 models, or while searching (`MobileModelSheet.tsx:57`). */
const val MODEL_SEARCH_THRESHOLD = 12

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

/** The provider row's value with 2+ agents (`MobileModelSheet.tsx:411-438`). */
fun providerValue(picker: ModelPickerState): String? {
    if (picker.agents.size < 2) return null
    return when (picker.models) {
        is ModelListState.Loading -> "Loading…"
        is ModelListState.Failed -> "Not loaded"
        else -> "${picker.agents.size} available"
    }
}

/** The pill's spoken label: `{model}. {effort}. {Mode} mode. {agent}` (`AgentModelSelector.tsx:382-389`). */
fun pillDescription(picker: ModelPickerState): String {
    val mode = picker.options.filterIsInstance<AgentOption.Choice>().firstOrNull { it.isMode }?.current
    return listOfNotNull(
        picker.label,
        picker.effortLabel,
        mode?.let { "${modeChipLabel(it.value, it.name)} mode" },
        picker.agentName,
    ).joinToString(". ")
}

/**
 * `MobileModelPill`: 36dp, radius 10, padding 4 / 6, gap 6, 15 `muted-foreground`. The agent
 * glyph, the label (truncates), the effort, the mode icon when not the default, then a 12dp
 * spinner while pending or a 12dp chevron. Pressed fill `foreground` at 6%.
 */
@Composable
internal fun ModelPill(picker: ModelPickerState, onClick: () -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val bg by animateColorAsState(
        if (pressed && picker.enabled) colors.foreground.copy(alpha = 0.06f) else colors.foreground.copy(alpha = 0f),
        tween(TroupeDurations.QUICK, easing = TroupeEasing.Out),
        label = "pill",
    )
    val ink = if (picker.enabled) colors.mutedForeground else colors.disabledForeground
    val description = pillDescription(picker)
    Row(
        modifier
            .height(36.dp)
            .background(bg, ControlShape)
            .clickable(interactionSource = interaction, indication = null, enabled = picker.enabled, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = description }
            .padding(start = 4.dp, end = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        AgentGlyph(
            logo = picker.agents.firstOrNull { it.id == picker.agentId }?.logo,
            size = 14.dp,
            tint = if (picker.enabled) colors.foreground.copy(alpha = 0.8f) else colors.disabledForeground,
        )
        Text(
            picker.label,
            style = TroupeTheme.typography.row,
            color = ink,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f, fill = false),
        )
        picker.effortLabel?.let { Text(it, style = TroupeTheme.typography.row, color = ink, maxLines = 1) }
        val mode = picker.modeId
        if (mode != null && mode != "default") {
            Icon(modeIcon(mode), contentDescription = null, tint = if (modeRisk(mode) == ModeRisk.Danger) colors.warning else ink, modifier = Modifier.size(14.dp))
        }
        if (picker.pending) {
            TroupeSpinner(size = 12.dp, tint = ink)
        } else {
            Icon(TroupeIcons.ChevronDown, contentDescription = null, tint = ink, modifier = Modifier.size(12.dp))
        }
    }
}

private fun ModelPickerState.routeFor(key: String?): ModelSheetRoute? = when {
    key == null -> null
    key == ModelSheetRoute.Providers.key -> ModelSheetRoute.Providers
    key.startsWith("option:") -> ModelSheetRoute.Option(key.removePrefix("option:"))
    else -> path.lastOrNull()
}

/**
 * `MobileModelSheet`: root `Select model` with the provider row, the options card (Effort, Mode,
 * Fast, Context window), the search field and the model list. The provider row pushes
 * `Providers`; an option row pushes its choice list. System back pops one level, then closes.
 */
@Composable
internal fun ModelSheet(picker: ModelPickerState, onEvent: (ModelPickerEvent) -> Unit) {
    val top = picker.path.lastOrNull()
    val title = when (top) {
        null -> "Select model"
        ModelSheetRoute.Providers -> "Providers"
        is ModelSheetRoute.Option -> picker.options.firstOrNull { it.id == top.optionId }?.label ?: "Options"
    }
    TroupeMobileSheet(
        visible = picker.sheetOpen,
        onDismissRequest = { onEvent(ModelPickerEvent.Close) },
        title = title,
        path = picker.path.map { it.key },
        onBack = { onEvent(ModelPickerEvent.Back) },
    ) { key ->
        when (val route = picker.routeFor(key)) {
            null -> ModelSheetRoot(picker, onEvent)
            ModelSheetRoute.Providers -> ProvidersView(picker, onEvent)
            is ModelSheetRoute.Option -> ChoiceView(picker, route.optionId, onEvent)
        }
    }
}

@Composable
private fun ModelSheetRoot(picker: ModelPickerState, onEvent: (ModelPickerEvent) -> Unit) {
    val multiAgent = picker.agents.size > 1
    SheetGroup(modifier = Modifier.testTag("picker-provider")) {
        SheetRow(
            title = picker.viewingName,
            overline = "Provider",
            leading = { EntryGlyph(picker.viewingName, picker.viewingAgent?.logo) },
            value = providerValue(picker),
            chevron = multiAgent,
            enabled = picker.enabled,
            onClick = if (multiAgent) ({ onEvent(ModelPickerEvent.OpenProviders) }) else null,
        )
    }
    val own = picker.viewingAgentId == picker.agentId
    if (own && picker.query.isBlank() && picker.options.isNotEmpty()) {
        OptionsCard(picker, onEvent)
    }
    val modelCount = (picker.models as? ModelListState.Loaded)?.models?.size ?: 0
    if (picker.query.isNotEmpty() || multiAgent || modelCount > MODEL_SEARCH_THRESHOLD) {
        SheetSearchField(
            value = picker.query,
            onValueChange = { onEvent(ModelPickerEvent.QueryChanged(it)) },
            placeholder = "Search models…",
            label = "Search models and agents",
            modifier = Modifier.testTag("picker-search"),
        )
    }
    when (val list = picker.models) {
        is ModelListState.Loading -> LoadingList(list.title)
        is ModelListState.Failed -> FailedCard(list, picker.enabled, onEvent)
        ModelListState.NoChoice -> ListMessage(if (own) "This agent gives no model choice." else "${picker.viewingName} gives no model choice.")
        is ModelListState.Loaded -> ModelList(picker, list, onEvent)
    }
    if (!own) {
        Hint(if (picker.emptyChat) "Starts this chat on ${picker.viewingName}" else "Switches to ${picker.viewingName} on the next send")
        if (picker.options.isNotEmpty()) Hint("Choose a model to set the options for ${picker.viewingName}.")
    }
}

@Composable
private fun Hint(text: String) {
    Text(text, style = TroupeTheme.typography.row, color = TroupeTheme.colors.mutedForeground, modifier = Modifier.padding(horizontal = 12.dp))
}

/** `ListMessage`: 64dp min, padding 8 / 6, the title in `foreground`, the detail muted. */
@Composable
private fun ListMessage(title: String, detail: String? = null, loading: Boolean = false) {
    val colors = TroupeTheme.colors
    Column(
        Modifier.fillMaxWidth().heightIn(min = 64.dp).padding(horizontal = 8.dp, vertical = 6.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp, Alignment.CenterVertically),
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
            if (loading) TroupeSpinner(size = 14.dp)
            Text(title, style = TroupeTheme.typography.row, color = colors.foreground)
        }
        detail?.let { Text(it, style = TroupeTheme.typography.row, color = colors.mutedForeground) }
    }
}

/** A 28dp status line with a 14dp spinner, then four 60dp skeleton rows (`MobileModelSheet.tsx:548-576`). */
@Composable
private fun LoadingList(title: String) {
    val colors = TroupeTheme.colors
    Row(
        Modifier.fillMaxWidth().height(28.dp).padding(start = 4.dp, end = 4.dp, bottom = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.Bottom,
    ) {
        TroupeSpinner(size = 14.dp, modifier = Modifier.padding(bottom = 2.dp))
        Text(title, style = TroupeTheme.typography.sheetRowSubtitle, color = colors.mutedForeground)
    }
    SheetGroup {
        repeat(4) { row ->
            Row(
                Modifier.fillMaxWidth().height(60.dp).padding(start = 14.dp),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(Modifier.size(18.dp).background(colors.skeleton, TroupeRadii.SmShape))
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Box(Modifier.size(if (row % 2 == 1) 80.dp else 112.dp, 12.dp).background(colors.skeleton, TroupeRadii.SmShape))
                    Box(Modifier.size(if (row % 2 == 1) 160.dp else 192.dp, 10.dp).background(colors.skeleton, TroupeRadii.SmShape))
                }
            }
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

@Composable
private fun ModelList(picker: ModelPickerState, list: ModelListState.Loaded, onEvent: (ModelPickerEvent) -> Unit) {
    val shown = filterModels(list.models, picker.query)
    if (picker.query.isNotBlank() && shown.isEmpty()) {
        ListMessage("No models or agents match.", "Try another name.")
        return
    }
    val favorites = shown.filter { it.favorite }
    if (favorites.isNotEmpty()) {
        SheetGroup(label = "Favorites") {
            favorites.forEach { ModelRow(it, it.id == list.currentModelId, picker.enabled, onEvent) }
        }
    }
    SheetGroup(label = if (favorites.isNotEmpty()) picker.viewingName else null) {
        shown.forEach { ModelRow(it, it.id == list.currentModelId, picker.enabled, onEvent) }
    }
    list.staleError?.let { ListMessage("$it. These models are from the last session.") }
}

/**
 * A grouped-sheet row with a custom trailing part, on `SheetRow`'s metrics: 48dp, or 60dp with a
 * subtitle; padding 8 / 14; gap 12; titles fade at the end; pressed or [selected] fill 10%.
 */
@Composable
private fun SheetLikeRow(
    title: String,
    modifier: Modifier = Modifier,
    subtitle: String? = null,
    selected: Boolean = false,
    enabled: Boolean = true,
    endPadding: Dp = 10.dp,
    role: Role = Role.Button,
    onClick: (() -> Unit)?,
    trailing: @Composable RowScope.() -> Unit = {},
) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val fill by animateColorAsState(
        if (selected || (pressed && enabled)) colors.foreground.copy(alpha = 0.10f) else colors.foreground.copy(alpha = 0f),
        tween(TroupeDurations.QUICK, easing = TroupeEasing.Out),
        label = "row-fill",
    )
    Row(
        modifier
            .fillMaxWidth()
            .background(fill)
            .then(
                if (onClick != null) {
                    Modifier.clickable(interactionSource = interaction, indication = null, enabled = enabled, role = role, onClick = onClick)
                } else {
                    Modifier
                },
            )
            .semantics { this.selected = selected }
            .heightIn(min = if (subtitle != null) 60.dp else 48.dp)
            .padding(start = 14.dp, end = endPadding),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f).padding(vertical = 8.dp)) {
            FadingText(title, type.sheetRowTitle, if (enabled) colors.foreground else colors.disabledForeground)
            subtitle?.let { FadingText(it, type.sheetRowSubtitle, colors.mutedForeground) }
        }
        trailing()
    }
}

@Composable
private fun FadingText(text: String, style: TextStyle, color: Color) {
    Text(text, style = style, color = color, maxLines = 1, softWrap = false, overflow = TextOverflow.Clip, modifier = Modifier.fillMaxWidth().fadeEnd())
}

/** A model row with its star aside: 44dp wide, `Star` 16 (`MobileModelSheet.tsx:90-114`). */
@Composable
private fun ModelRow(model: ModelChoice, selected: Boolean, enabled: Boolean, onEvent: (ModelPickerEvent) -> Unit) {
    val colors = TroupeTheme.colors
    SheetLikeRow(
        title = model.name,
        subtitle = model.description,
        selected = selected,
        enabled = enabled,
        endPadding = 0.dp,
        onClick = { onEvent(ModelPickerEvent.SelectModel(model.id)) },
    ) {
        Box(
            Modifier
                .width(44.dp)
                .heightIn(min = 48.dp)
                .clickable(interactionSource = null, indication = null, role = Role.Button) {
                    onEvent(ModelPickerEvent.ToggleFavorite(model.id, !model.favorite))
                }
                .semantics { contentDescription = if (model.favorite) "Remove from favorites" else "Add to favorites" },
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                TroupeIcons.Star,
                contentDescription = null,
                tint = if (model.favorite) colors.foreground else colors.mutedForeground.copy(alpha = 0.6f),
                modifier = Modifier.size(16.dp),
            )
        }
    }
}

/**
 * The options card: Effort, Mode, Fast, Context window, then the rest (`MobileSheetOptions.tsx`).
 * Radio options show their value and push a choice list; the mode value shows its icon and
 * `Ask first` for the default, in `warning` for a risky mode. Toggles are iOS switches.
 */
@Composable
private fun OptionsCard(picker: ModelPickerState, onEvent: (ModelPickerEvent) -> Unit) {
    val colors = TroupeTheme.colors
    SheetGroup {
        picker.options.forEach { option ->
            when (option) {
                is AgentOption.Toggle -> SheetLikeRow(
                    title = option.label,
                    enabled = picker.enabled,
                    role = Role.Switch,
                    modifier = Modifier.switchSemantics(option.checked, option.label),
                    onClick = { onEvent(ModelPickerEvent.ToggleOption(option.id, !option.checked)) },
                ) { IosSwitch(option.checked, enabled = picker.enabled) }
                is AgentOption.Choice -> {
                    val current = option.current
                    val risky = option.isMode && modeRisk(current?.value) == ModeRisk.Danger
                    val tone = if (risky) colors.warning else colors.mutedForeground
                    SheetLikeRow(
                        title = option.label,
                        enabled = picker.enabled,
                        onClick = { onEvent(ModelPickerEvent.OpenOption(option.id)) },
                    ) {
                        if (current != null) {
                            Row(
                                Modifier.widthIn(max = 180.dp),
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                if (option.isMode) Icon(modeIcon(current.value), contentDescription = null, tint = tone, modifier = Modifier.size(16.dp))
                                Text(
                                    if (option.isMode) modeChipLabel(current.value, current.name) else current.name,
                                    style = TroupeTheme.typography.sheetRowTitle,
                                    color = tone,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                        }
                        Icon(TroupeIcons.ChevronRight, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
                    }
                }
            }
        }
    }
}

/** A radio list for one option; a tap applies the choice and pops back. */
@Composable
private fun ChoiceView(picker: ModelPickerState, optionId: String, onEvent: (ModelPickerEvent) -> Unit) {
    val option = picker.options.firstOrNull { it.id == optionId } as? AgentOption.Choice ?: return
    SheetGroup {
        option.choices.forEach { choice ->
            SheetRow(
                title = choice.name,
                subtitle = choice.description,
                icon = if (option.isMode) modeIcon(choice.value) else null,
                selected = choice.value == option.value,
                enabled = picker.enabled && !choice.unavailable,
                onClick = {
                    if (choice.value == option.value) onEvent(ModelPickerEvent.Back) else onEvent(ModelPickerEvent.SetOption(option.id, choice.value))
                },
            )
        }
    }
}

/** `Providers`: search, then Ready / Needs setup / Install groups (`MobileProviderList.tsx`). */
@Composable
private fun ProvidersView(picker: ModelPickerState, onEvent: (ModelPickerEvent) -> Unit) {
    SheetSearchField(
        value = picker.providerQuery,
        onValueChange = { onEvent(ModelPickerEvent.ProviderQueryChanged(it)) },
        placeholder = "Search providers…",
        label = "Search providers",
    )
    val shown = filterAgents(picker.agents, picker.providerQuery)
    if (shown.isEmpty()) {
        ListMessage("No providers match.", "Try another name.")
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
                    chevron = group != AgentGroup.Ready,
                    selected = group == AgentGroup.Ready && agent.id == picker.viewingAgentId,
                    enabled = picker.enabled,
                    onClick = { onEvent(ModelPickerEvent.PickAgent(agent.id)) },
                )
            }
        }
    }
}
