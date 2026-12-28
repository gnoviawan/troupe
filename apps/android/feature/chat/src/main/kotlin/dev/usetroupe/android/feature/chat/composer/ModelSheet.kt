package dev.usetroupe.android.feature.chat.composer

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.max
import androidx.compose.ui.unit.min
import dev.usetroupe.android.core.design.LocalRowEnd
import dev.usetroupe.android.core.design.LocalTextEdge
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.FramedSheet
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.softEdges
import kotlinx.coroutines.delay

/** The agents that are not on the sheet itself. */
const val MORE_AGENTS = "More agents"

/** From here on a list of models can be searched. */
private const val SEARCH_FROM = 9

/** The clock stands for a choice, so not for one thing. */
private const val RECENT_FROM = 2

/** How long an effort that was picked is seen before the sheet goes. */
private const val SEEN_MS = 260L

private val GrabHandleHeight = 22.dp
private val MostHeight = 600.dp

/** What is free at the bottom under the last line, also on a phone that says nothing of its own bar. */
private val LeastBottom = 28.dp

/** What stands beside the agents. */
private enum class Beside { Models, Recent, Search }

/**
 * What a chat runs on: the agents at the side, the models of the picked one, and at the bottom what the picked
 * model can be set to, the effort last. The sheet has one height for every agent, model and answer, and only the
 * list scrolls. A model leaves it open, an effort closes it.
 */
@Composable
internal fun ModelSheet(picker: ModelPickerState, context: ContextMeter?, onEvent: (ModelPickerEvent) -> Unit, onCompact: () -> Unit) {
    val open = picker.sheetOpen && ModelSheetRoute.Mode !in picker.path
    // While it closes it keeps what it showed: the state behind it is back at its start by then.
    val shown = remember { Shown(picker) }
    if (open) shown.picker = picker
    val last = shown.picker

    var beside by remember { mutableStateOf(if (picker.query.isEmpty()) Beside.Models else Beside.Search) }
    var leaving by remember { mutableStateOf(false) }
    val focus = LocalFocusManager.current
    fun modelsAgain() {
        if (last.query.isNotEmpty()) onEvent(ModelPickerEvent.QueryChanged(""))
        if (beside == Beside.Search) focus.clearFocus()
        beside = Beside.Models
    }
    fun send(event: ModelPickerEvent) {
        leaving = false
        onEvent(event)
    }
    LaunchedEffect(open) {
        leaving = false
        if (open && picker.query.isEmpty()) beside = Beside.Models
    }
    val seen = if (TroupeTheme.reducedMotion) 0L else SEEN_MS
    LaunchedEffect(leaving) {
        if (!leaving) return@LaunchedEffect
        delay(seen)
        onEvent(ModelPickerEvent.Close)
    }

    val searching by animateFloatAsState(if (beside == Beside.Search) 1f else 0f, TroupeTheme.motion.sheet(opening = beside == Beside.Search), label = "model-search")
    val needed = GrabHandleHeight + headerHeight() + lineHeight() * 3 + settingsPartHeight(others = true, context = true, bottom = LeastBottom)
    val top = WindowInsets.statusBars.asPaddingValues().calculateTopPadding() + 10.dp
    FramedSheet(
        visible = open,
        onDismissRequest = { onEvent(ModelPickerEvent.Close) },
        height = { room, screen ->
            val still = max(min(screen * 0.72f, MostHeight), needed).coerceAtMost(screen * 0.9f).coerceAtMost(room - top)
            still + (room - top - still) * searching
        },
        modifier = Modifier.semantics { paneTitle = "Model" },
    ) { bottom ->
        BackHandler(enabled = open && (last.path.isNotEmpty() || beside == Beside.Search)) {
            if (last.path.isNotEmpty()) send(ModelPickerEvent.Back) else modelsAgain()
        }
        val free = max(bottom, LeastBottom)
        val rail = @Composable {
            AgentRail(
                last,
                recent = if (last.recent.size >= RECENT_FROM) beside == Beside.Recent else null,
                bottom = free,
                onRecent = {
                    if (last.path.isNotEmpty()) send(ModelPickerEvent.Back)
                    modelsAgain()
                    beside = Beside.Recent
                },
                onAgent = { agent ->
                    when {
                        agent.id != last.pickedId -> send(ModelPickerEvent.PickAgent(agent.id))
                        last.path.isNotEmpty() -> send(ModelPickerEvent.Back)
                    }
                    modelsAgain()
                },
                onMore = { anyCanStart ->
                    modelsAgain()
                    send(if (anyCanStart) ModelPickerEvent.OpenMoreAgents else ModelPickerEvent.OpenAgents)
                },
            )
        }
        Row(Modifier.fillMaxSize()) {
            if (AgentRailSide == RailSide.Start) rail()
            Column(Modifier.weight(1f).fillMaxHeight().padding(if (AgentRailSide == RailSide.Start) PaddingValues(end = 12.dp) else PaddingValues(start = 12.dp))) {
                ModelSheetHeader(
                    last,
                    beside == Beside.Recent,
                    searching = beside == Beside.Search,
                    onEvent = ::send,
                    onSearch = { if (it) beside = Beside.Search else modelsAgain() },
                )
                CompositionLocalProvider(LocalTextEdge provides 12.dp, LocalRowEnd provides 12.dp) {
                    Pages(last.path.lastOrNull(), Modifier.weight(1f).fillMaxWidth()) { page ->
                        when (page) {
                            null -> Root(last, context, beside, free, ::send, onCompact, onLeave = { leaving = true }, onPicked = { focus.clearFocus() })
                            else -> Page(last, page, free, ::send)
                        }
                    }
                }
            }
            if (AgentRailSide == RailSide.End) rail()
        }
    }
}

private class Shown(var picker: ModelPickerState)

/** A page comes in from the side over the list it belongs to. The agents and the header stand still. */
@Composable
private fun Pages(page: ModelSheetRoute?, modifier: Modifier, content: @Composable (ModelSheetRoute?) -> Unit) {
    val motion = TroupeTheme.motion
    AnimatedContent(
        page,
        modifier.clipToBounds(),
        transitionSpec = {
            val deeper = targetState != null && (initialState == null || targetState is ModelSheetRoute.Option)
            val move = motion.sheet<IntOffset>(opening = deeper)
            when {
                motion.reduced -> EnterTransition.None togetherWith ExitTransition.None
                deeper -> slideInHorizontally(move) { it } togetherWith slideOutHorizontally(move) { -it / 3 }
                else -> slideInHorizontally(move) { -it / 3 } togetherWith slideOutHorizontally(move) { it }
            }.also { it.targetContentZIndex = if (deeper) 1f else -1f }
        },
        contentKey = { it?.key },
        label = "model-sheet-page",
    ) { Box(Modifier.fillMaxSize().background(TroupeTheme.colors.popover)) { content(it) } }
}

@Composable
private fun Root(
    picker: ModelPickerState,
    context: ContextMeter?,
    beside: Beside,
    bottom: Dp,
    onEvent: (ModelPickerEvent) -> Unit,
    onCompact: () -> Unit,
    onLeave: () -> Unit,
    onPicked: () -> Unit,
) {
    if (beside == Beside.Recent) {
        RecentList(picker, bottom, onPick = { pick, isSet ->
            if (isSet) {
                onEvent(ModelPickerEvent.Close)
            } else {
                onEvent(ModelPickerEvent.PickRecent(pick))
                onLeave()
            }
        }, modifier = Modifier.fillMaxSize())
        return
    }
    val armed = picker.agents.firstOrNull { it.id == picker.armedId }
    val hint = picker.agent?.let(::agentHint)
    if (armed != null || hint != null) {
        if (armed != null) {
            RowNote("${armed.name} takes over with your next message and starts with its own model and mode. Tap ${picker.agentName} to stay with it.")
        } else {
            SheetRow(
                title = "Set up ${picker.agentName}",
                subtitle = hint,
                chevron = true,
                onClick = { onEvent(ModelPickerEvent.OpenAgents) },
                modifier = Modifier.testTag("picker-agent-hint"),
            )
        }
        return
    }
    // The line of the other settings stays while the next model is asked for, or has none.
    var known by remember(picker.agentId) { mutableStateOf(emptyList<AgentOption>()) }
    val others = picker.settings.otherSettings
    if (others.isNotEmpty() && others != known) known = others
    val line = known.isNotEmpty() || picker.agentSettings.hasOthers
    val keyboard = WindowInsets.ime
    val density = LocalDensity.current
    val typing by remember(keyboard, density) { derivedStateOf { keyboard.getBottom(density) > 0 } }
    val settings = settingsPartHeight(line, context != null, bottom)
    val rows = lineHeight() * 3
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val giveWay = typing && beside == Beside.Search && maxHeight - settings < rows
        Column(Modifier.fillMaxSize()) {
            key(picker.agentId) {
                Models(picker, beside == Beside.Search, if (giveWay) bottom else 0.dp, onEvent, onPicked, Modifier.weight(1f).fillMaxWidth())
            }
            if (picker.models is ModelListState.Failed) {
                // Without the models there is nothing to set, and nothing to say about it.
                Box(Modifier.fillMaxWidth().height(settings).padding(top = settingsPartTop(line))) { if (context != null) ContextRow(context, picker.enabled, onCompact) }
            } else if (!giveWay) {
                ModelSettingsPart(
                    picker,
                    onEvent,
                    onEffort = { option, value ->
                        if (value == option.value) {
                            onEvent(ModelPickerEvent.Close)
                        } else {
                            onEvent(ModelPickerEvent.SetOption(option.id, value))
                            onLeave()
                        }
                    },
                    others = if (picker.settings == ModelSettings.Asking) known else others,
                    line = line,
                    over = context?.let { { ContextRow(it, picker.enabled, onCompact) } },
                    modifier = Modifier.padding(end = 4.dp, bottom = bottom).testTag("picker-settings"),
                )
            }
        }
    }
}

@Composable
private fun Models(picker: ModelPickerState, searching: Boolean, bottom: Dp, onEvent: (ModelPickerEvent) -> Unit, onPicked: () -> Unit, modifier: Modifier) {
    when (val list = picker.models) {
        is ModelListState.Loaded -> ModelList(
            list,
            picker.query,
            searching,
            picker.enabled,
            bottom,
            onPick = { model ->
                onPicked()
                // The picked one again: nothing to change, so done.
                onEvent(if (model.id == list.currentModelId) ModelPickerEvent.Close else ModelPickerEvent.SelectModel(model.id))
            },
            modifier = modifier,
        )
        is ModelListState.Loading -> LoadingModels(list.title, modifier)
        is ModelListState.Failed -> Column(modifier.verticalScroll(rememberScrollState())) { ModelsFailed(list, picker.enabled, onEvent) }
        ModelListState.NoChoice -> RowNote("${picker.agentName} gives no model choice.", modifier)
        ModelListState.UntilStart -> RowNote("Starts on ${picker.agentName}'s default model. You can change it once the chat runs.", modifier)
    }
}

@Composable
private fun LoadingModels(title: String, modifier: Modifier) {
    val colors = TroupeTheme.colors
    Column(modifier.clipToBounds()) {
        Row(Modifier.heightIn(min = 48.dp).padding(horizontal = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            TroupeSpinner(size = 14.dp)
            Text(title, style = TroupeTheme.typography.listSecond, color = colors.mutedForeground)
        }
        listOf(112.dp, 80.dp, 136.dp).forEach { width ->
            Box(Modifier.heightIn(min = 48.dp).padding(horizontal = 12.dp), contentAlignment = Alignment.CenterStart) {
                Box(Modifier.size(width, 12.dp).background(colors.skeleton, TroupeRadii.SmShape))
            }
        }
    }
}

@Composable
private fun ModelsFailed(list: ModelListState.Failed, enabled: Boolean, onEvent: (ModelPickerEvent) -> Unit) {
    Column(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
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

/** A page over the models: the agents behind the plus, the other settings, or all the values of one. */
@Composable
private fun Page(picker: ModelPickerState, page: ModelSheetRoute, bottom: Dp, onEvent: (ModelPickerEvent) -> Unit) {
    val scroll = rememberScrollState()
    Column(Modifier.fillMaxSize().softEdges(scroll).verticalScroll(scroll).padding(top = 4.dp, bottom = bottom)) {
        when (page) {
            ModelSheetRoute.MoreAgents -> MoreAgents(picker, onEvent)
            MoreSettings -> picker.settings.otherSettings.forEach { SettingLine(it, picker.enabled, onEvent) }
            is ModelSheetRoute.Option -> OptionList(picker, page.optionId, onEvent)
            else -> Unit
        }
    }
}

@Composable
private fun OptionList(picker: ModelPickerState, optionId: String, onEvent: (ModelPickerEvent) -> Unit) {
    val option = picker.choice(optionId) ?: return
    option.choices.forEach { choice ->
        PickLine(
            title = choice.name,
            about = choice.description,
            picked = choice.value == option.value,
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

/** Whether the header offers the search: not for a list one can see whole, or an agent that takes over later. */
internal val ModelPickerState.searchable: Boolean
    get() = armedId == null && (models as? ModelListState.Loaded)?.models.orEmpty().size >= SEARCH_FROM
