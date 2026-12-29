package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.AgentLogo
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.Segment
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.keycap
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.SheetSearchField
import dev.usetroupe.android.core.design.sheet.SheetSwitchRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet

/** The agents that are not on the sheet itself. */
const val MORE_AGENTS = "More agents"

/** From here on a list of models has a search field, and starts short: what is under it stays in reach. */
private const val SEARCH_FROM = 9

/**
 * What a chat runs on, on one page: the agents, the models of the picked one, its effort and other
 * options, how full its context is and what is left of its account. An agent changes the page, a model
 * closes it, so another model is two taps away.
 */
@Composable
internal fun ModelSheet(picker: ModelPickerState, context: ContextMeter?, onEvent: (ModelPickerEvent) -> Unit, onCompact: () -> Unit) {
    val path = if (ModelSheetRoute.Mode in picker.path) emptyList() else picker.path
    TroupeMobileSheet(
        visible = picker.sheetOpen && ModelSheetRoute.Mode !in picker.path,
        onDismissRequest = { onEvent(ModelPickerEvent.Close) },
        title = when (val top = path.lastOrNull()) {
            ModelSheetRoute.MoreAgents -> MORE_AGENTS
            is ModelSheetRoute.Option -> picker.choice(top.optionId)?.label ?: "Options"
            else -> ""
        },
        path = path.map { it.key },
        onBack = { onEvent(ModelPickerEvent.Back) },
        bodyPadding = PaddingValues(0.dp),
        bodySpacing = 0.dp,
    ) { route ->
        when {
            route == null -> ModelPage(picker, context, onEvent, onCompact)
            route == ModelSheetRoute.MoreAgents.key -> MoreAgents(picker, onEvent)
            else -> OptionList(picker, optionId = route.removePrefix("option:"), onEvent)
        }
    }
}

@Composable
private fun ModelPage(picker: ModelPickerState, context: ContextMeter?, onEvent: (ModelPickerEvent) -> Unit, onCompact: () -> Unit) {
    val (ready, more) = pickerAgents(picker)
    AgentRail(picker, ready, more, onEvent)
    val armed = picker.agents.firstOrNull { it.id == picker.armedId }
    if (armed != null) {
        RowNote("${armed.name} takes over with your next message and starts with its own model and mode. Tap ${picker.agentName} to stay with it.")
        return
    }
    val hint = picker.agent?.let(::agentHint)
    if (hint == null) {
        Models(picker, onEvent)
    } else {
        SheetRow(
            title = "Set up ${picker.agentName}",
            subtitle = hint,
            chevron = true,
            onClick = { onEvent(ModelPickerEvent.OpenAgents) },
            modifier = Modifier.testTag("picker-agent-hint"),
        )
    }
    Settings(picker, onEvent)
    context?.let { ContextRow(it, picker.enabled, onCompact) }
    picker.account?.let { AccountUseRow(it) { onEvent(ModelPickerEvent.OpenAccounts) } }
}

/** The agents that can start, with the name of the picked one. The plus goes straight to the Agents page when nothing in [more] can. */
@Composable
private fun AgentRail(picker: ModelPickerState, agents: List<AgentChoice>, more: List<AgentChoice>, onEvent: (ModelPickerEvent) -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .testTag("picker-agents")
            .horizontalScroll(rememberScrollState())
            .selectableGroup()
            .padding(start = 20.dp, top = 6.dp, end = 20.dp, bottom = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        agents.forEach { agent ->
            val picked = agent.id == picker.pickedId
            AgentTab(agent, picked, picker.enabled) { if (!picked) onEvent(ModelPickerEvent.PickAgent(agent.id)) }
        }
        if (more.isNotEmpty()) {
            TroupeIconButton(
                TroupeIcons.Plus,
                contentDescription = MORE_AGENTS,
                onClick = { onEvent(if (more.any { it.pickable }) ModelPickerEvent.OpenMoreAgents else ModelPickerEvent.OpenAgents) },
                enabled = picker.enabled,
                iconSize = 19.dp,
                tint = TroupeTheme.colors.mutedForeground,
                modifier = Modifier.testTag("picker-more-agents"),
            )
        }
    }
}

@Composable
private fun AgentTab(agent: AgentChoice, picked: Boolean, enabled: Boolean, onPick: () -> Unit) {
    val colors = TroupeTheme.colors
    val seen = remember { BringIntoViewRequester() }
    LaunchedEffect(picked) { if (picked) seen.bringIntoView() }
    Row(
        Modifier
            .bringIntoViewRequester(seen)
            .testTag("picker-agent-${agent.id}")
            .heightIn(min = 44.dp)
            .widthIn(min = 44.dp)
            .then(if (picked) Modifier.keycap(TroupeRadii.ButtonShape, raised = true) else Modifier)
            .selectable(picked, interactionSource = null, indication = null, enabled = enabled, role = Role.Tab, onClick = onPick)
            .semantics { contentDescription = agent.name }
            .padding(horizontal = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.alpha(if (agent.group == AgentGroup.Ready) 1f else 0.45f)) {
            AgentLogo(agent.logo, 19.dp, tint = if (picked) colors.foreground else colors.mutedForeground) {
                EntryGlyph(agent.name, null, size = 19.dp)
            }
        }
        if (picked) {
            Text(agent.name, style = TroupeTheme.typography.control, color = colors.foreground, maxLines = 1, modifier = Modifier.clearAndSetSemantics {})
        }
    }
}

@Composable
private fun Models(picker: ModelPickerState, onEvent: (ModelPickerEvent) -> Unit) {
    when (val list = picker.models) {
        is ModelListState.Loading -> LoadingModels(list.title)
        is ModelListState.Failed -> ModelsFailed(list, picker.enabled, onEvent)
        ModelListState.NoChoice -> RowNote("${picker.agentName} gives no model choice.")
        ModelListState.UntilStart -> RowNote("Starts on ${picker.agentName}'s default model. You can change it once the chat runs.")
        is ModelListState.Loaded -> {
            var all by rememberSaveable(picker.agentId) { mutableStateOf(false) }
            if (list.models.size >= SEARCH_FROM) {
                SheetSearchField(
                    value = picker.query,
                    onValueChange = { onEvent(ModelPickerEvent.QueryChanged(it)) },
                    placeholder = "Search models",
                    label = "Search models",
                    modifier = Modifier.padding(start = 24.dp, end = 24.dp, bottom = 6.dp).testTag("picker-search"),
                )
            }
            val short = !all && picker.query.isBlank() && list.models.size >= SEARCH_FROM
            val shown = if (short) firstModels(list.models, list.currentModelId) else filterModels(list.models, picker.query)
            if (shown.isEmpty()) RowNote("No model has that name.")
            shown.forEach { model ->
                SheetRow(
                    title = model.drawn,
                    subtitle = model.description,
                    selected = model.id == list.currentModelId,
                    enabled = picker.enabled,
                    onClick = { onEvent(ModelPickerEvent.SelectModel(model.id)) },
                    modifier = Modifier.testTag("picker-model-${model.id}").then(
                        if (model.drawn == model.name) Modifier else Modifier.semantics { contentDescription = listOfNotNull(model.name, model.description).joinToString(". ") },
                    ),
                )
            }
            if (short) SheetRow(title = "All ${list.models.size} models", chevron = true, onClick = { all = true }, modifier = Modifier.testTag("picker-all-models"))
        }
    }
}

@Composable
private fun Loading(title: String) {
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        TroupeSpinner(size = 14.dp)
        Text(title, style = TroupeTheme.typography.listSecond, color = TroupeTheme.colors.mutedForeground)
    }
}

@Composable
private fun LoadingModels(title: String) {
    val colors = TroupeTheme.colors
    Loading(title)
    repeat(3) { row ->
        Column(
            Modifier.fillMaxWidth().heightIn(min = 52.dp).padding(horizontal = 24.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterVertically),
        ) {
            Box(Modifier.size(if (row % 2 == 1) 80.dp else 112.dp, 12.dp).background(colors.skeleton, TroupeRadii.SmShape))
            Box(Modifier.size(if (row % 2 == 1) 160.dp else 192.dp, 10.dp).background(colors.skeleton, TroupeRadii.SmShape))
        }
    }
}

@Composable
private fun ModelsFailed(list: ModelListState.Failed, enabled: Boolean, onEvent: (ModelPickerEvent) -> Unit) {
    Column(Modifier.fillMaxWidth().padding(start = 24.dp, top = 4.dp, end = 24.dp, bottom = 8.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Text(list.title, style = TroupeTheme.typography.listTitle, color = TroupeTheme.colors.foreground)
        list.detail?.let {
            Text(it, style = TroupeTheme.typography.listSecond, color = TroupeTheme.colors.mutedForeground, maxLines = 6, overflow = TextOverflow.Ellipsis)
        }
        Row(Modifier.padding(top = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            list.actions.forEach { label ->
                TroupeButton(
                    label,
                    onClick = { onEvent(ModelPickerEvent.ListAction(label)) },
                    variant = TroupeButtonVariant.Secondary,
                    size = TroupeButtonSize.PhoneSmall,
                    enabled = enabled,
                )
            }
        }
    }
}

/** What the picked model can be set to. */
@Composable
private fun Settings(picker: ModelPickerState, onEvent: (ModelPickerEvent) -> Unit) {
    val settings = picker.settings
    // A list that loads, or did not come, says it for both.
    if (picker.models is ModelListState.Loaded) {
        if (settings == ModelSettings.Asking) Loading("Loading settings\u2026")
        if (settings is ModelSettings.Unknown && settings.canRetry) {
            SheetRow(
                title = "The settings did not load",
                subtitle = settings.detail,
                value = "Try again",
                enabled = picker.enabled,
                onClick = { onEvent(ModelPickerEvent.AskSettings) },
                modifier = Modifier.testTag("picker-settings-retry"),
            )
        }
    }
    settingRows(settings).forEach { row ->
        when (row) {
            is SettingRow.Segmented -> {
                SectionLabel(row.label, top = 14.dp)
                Segment(
                    row.segments,
                    selected = row.value,
                    onSelect = { onEvent(ModelPickerEvent.SetOption(row.optionId, it)) },
                    label = row.label,
                    enabled = picker.enabled,
                    modifier = Modifier.padding(start = 24.dp, top = 6.dp, end = 24.dp, bottom = 10.dp).testTag("picker-segment-${row.optionId}"),
                )
            }
            is SettingRow.Choices -> SheetRow(
                title = row.label,
                value = row.valueName,
                chevron = true,
                enabled = picker.enabled,
                onClick = { onEvent(ModelPickerEvent.OpenOption(row.optionId)) },
                modifier = Modifier.testTag("picker-option-${row.optionId}"),
            )
            is SettingRow.Toggle -> SheetSwitchRow(
                title = row.label,
                checked = row.checked,
                onCheckedChange = { onEvent(ModelPickerEvent.ToggleOption(row.optionId, it)) },
                enabled = picker.enabled,
            )
        }
    }
}

@Composable
private fun OptionList(picker: ModelPickerState, optionId: String, onEvent: (ModelPickerEvent) -> Unit) {
    val option = picker.choice(optionId) ?: return
    option.choices.forEach { choice ->
        SheetRow(
            title = choice.name,
            subtitle = choice.description,
            selected = choice.value == option.value,
            enabled = picker.enabled && !choice.unavailable,
            onClick = { onEvent(if (choice.value == option.value) ModelPickerEvent.Back else ModelPickerEvent.SetOption(option.id, choice.value)) },
            modifier = Modifier.testTag("picker-choice-${choice.value}"),
        )
    }
}

@Composable
private fun MoreAgents(picker: ModelPickerState, onEvent: (ModelPickerEvent) -> Unit) {
    pickerAgents(picker).more.filter { it.pickable }.forEach { agent ->
        SheetRow(
            title = agent.name,
            leading = { EntryGlyph(agent.name, agent.logo, size = 20.dp) },
            enabled = picker.enabled,
            onClick = { onEvent(ModelPickerEvent.PickAgent(agent.id)) },
            modifier = Modifier.testTag("picker-agent-${agent.id}"),
        )
    }
    SheetRow(
        title = "Install or sign in to an agent",
        chevron = true,
        onClick = { onEvent(ModelPickerEvent.OpenAgents) },
        modifier = Modifier.testTag("picker-open-agents"),
    )
}

internal fun ModelPickerState.choice(optionId: String): AgentOption.Choice? =
    options.firstOrNull { it.id == optionId } as? AgentOption.Choice
