package dev.usetroupe.android.feature.chat.composer

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.Transition
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.updateTransition
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalViewConfiguration
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.max
import dev.usetroupe.android.core.design.LocalRowEnd
import dev.usetroupe.android.core.design.LocalTextEdge
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.SystemBackHandler
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.blockTouches
import dev.usetroupe.android.core.design.sheet.FramedSheet
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.sheetFrameHeight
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

/** What is free at the bottom under the last line, also on a phone that says nothing of its own bar. */
private val LeastBottom = 28.dp

/** What stands beside the agents while no page does. */
private enum class Beside { Models, Recent, Search }

/**
 * What a chat runs on: the agents at the side, the models of the picked one beside them, and over those the page of
 * the picked model with its levels. The sheet has one height for every agent, model and answer, and only what stands
 * beside the agents scrolls. A model leads to its page, a level closes the sheet.
 */
@Composable
internal fun ModelSheet(picker: ModelPickerState, context: ContextMeter?, onEvent: (ModelPickerEvent) -> Unit, onCompact: () -> Unit) {
    val open = picker.sheetOpen && ModelSheetRoute.Mode !in picker.path
    // While it closes it keeps what it showed: the state behind it is back at its start by then.
    val shown = remember { Shown(picker) }
    if (open) shown.picker = picker
    val last = shown.picker

    // Each opening starts anew from its first frame on: what the last one left, like a search, would be seen to go.
    if (open && !shown.open) shown.opening++
    shown.open = open
    val opening = shown.opening
    var beside by remember(opening) { mutableStateOf(if (picker.query.isEmpty()) Beside.Models else Beside.Search) }
    var leaving by remember(opening) { mutableStateOf(false) }
    var place by remember(opening, last.agentId) { mutableStateOf(ListPlace()) }
    // What the agents at the side change is there at once. So is the page the level in the chip opens the sheet on.
    var still by remember(opening) { mutableStateOf(true) }
    var touches by remember { mutableIntStateOf(0) }
    val focus = LocalFocusManager.current
    /** Only what the sheet itself holds. Each tap sends one event: the state under a second one may still be the old. */
    fun modelsAgain() {
        if (beside == Beside.Search) {
            focus.clearFocus()
            place = ListPlace()
        }
        beside = Beside.Models
    }
    fun send(event: ModelPickerEvent) {
        leaving = false
        still = event is ModelPickerEvent.PickAgent
        onEvent(event)
    }
    fun level(option: AgentOption.Choice, value: String) {
        if (value == option.value) return onEvent(ModelPickerEvent.Close)
        send(ModelPickerEvent.SetOption(option.id, value))
        leaving = true
    }
    /** The models of the agent, from whichever page. */
    fun backToModels() {
        if (last.path.isNotEmpty() || last.query.isNotEmpty()) send(ModelPickerEvent.Open)
        still = true
        modelsAgain()
    }
    fun back() {
        if (last.path.size > 1 || last.path.isNotEmpty() && beside != Beside.Search) return send(ModelPickerEvent.Back)
        // The search stood behind the page so far; from there it is the whole list again.
        send(ModelPickerEvent.Open)
        modelsAgain()
    }
    val seen = if (TroupeTheme.reducedMotion) 0L else SEEN_MS
    LaunchedEffect(leaving, open) {
        if (!leaving || !open) return@LaunchedEffect
        delay(seen)
        onEvent(ModelPickerEvent.Close)
    }

    val searches = beside == Beside.Search && last.path.isEmpty()
    val searching by key(opening) { animateFloatAsState(if (searches) 1f else 0f, TroupeTheme.motion.sheet(opening = searches), label = "model-search") }
    val needed = GrabHandleHeight + headerHeight() + lineHeight() * 3 + lineHeight(text = 40, round = 8.dp) + LeastBottom
    val top = WindowInsets.statusBars.asPaddingValues().calculateTopPadding() + 10.dp
    FramedSheet(
        visible = open,
        onDismissRequest = { onEvent(ModelPickerEvent.Close) },
        height = { room, screen ->
            val still = max(sheetFrameHeight(room, screen), needed).coerceAtMost(screen * 0.9f).coerceAtMost(room - top)
            still + (room - top - still) * searching
        },
        modifier = Modifier.semantics { paneTitle = "Model" },
    ) { bottom ->
        SystemBackHandler(enabled = open && (last.path.isNotEmpty() || beside == Beside.Search)) {
            back()
        }
        val free = max(bottom, LeastBottom)
        val rail = @Composable {
            AgentRail(
                last,
                recent = if (last.recent.size >= RECENT_FROM) beside == Beside.Recent else null,
                bottom = free,
                onRecent = {
                    backToModels()
                    beside = Beside.Recent
                },
                onAgent = { agent ->
                    if (agent.id == last.pickedId) {
                        backToModels()
                    } else {
                        send(ModelPickerEvent.PickAgent(agent.id))
                        modelsAgain()
                    }
                },
                onMore = { anyCanStart ->
                    modelsAgain()
                    send(if (anyCanStart) ModelPickerEvent.OpenMoreAgents else ModelPickerEvent.OpenAgents)
                },
            )
        }
        Row(
            Modifier.fillMaxSize().pointerInput(Unit) {
                awaitEachGesture {
                    awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                    touches++
                }
            },
        ) {
            if (AgentRailSide == RailSide.Start) rail()
            val page = last.path.lastOrNull()
            val pages = updateTransition(page, label = "model-sheet-page")
            // The page that takes touches. Without motion a new one is there at once, and the way back is over before a
            // double tap is: the second tap would land on it.
            var ready by remember { mutableStateOf(page) }
            val doubleTap = LocalViewConfiguration.current.doubleTapTimeoutMillis
            LaunchedEffect(page) {
                if (page != ready) delay(doubleTap)
                ready = page
            }
            Column(
                // The second tap of a quick double tap is not meant for what comes in under the finger.
                Modifier.weight(1f).fillMaxHeight().blockTouches(pages) { pages.currentState != pages.targetState || ready != pages.targetState }
                    .padding(if (AgentRailSide == RailSide.Start) PaddingValues(end = 12.dp) else PaddingValues(start = 12.dp)),
            ) {
                ModelSheetHeader(
                    last,
                    beside == Beside.Recent,
                    searching = beside == Beside.Search,
                    onEvent = { if (it == ModelPickerEvent.Back) back() else send(it) },
                    onSearch = { if (it) beside = Beside.Search else backToModels() },
                )
                CompositionLocalProvider(LocalTextEdge provides 12.dp, LocalRowEnd provides 12.dp) {
                    Pages(pages, still, Modifier.weight(1f).fillMaxWidth()) { page ->
                        when (page) {
                            null -> Root(
                                last, context, beside, place, free, ::send, onCompact,
                                onLeave = {
                                    focus.clearFocus()
                                    leaving = true
                                },
                                onPage = { focus.clearFocus() },
                                onLevel = ::level,
                            )
                            else -> Page(last, page, touches, free, ::send, ::level)
                        }
                    }
                }
            }
            if (AgentRailSide == RailSide.End) rail()
        }
    }
}

private class Shown(var picker: ModelPickerState, var open: Boolean = false, var opening: Int = 0)

/** A page comes in from the side over the list it belongs to, or is there at once when [still]. The agents stand still. */
@Composable
private fun Pages(pages: Transition<ModelSheetRoute?>, still: Boolean, modifier: Modifier, content: @Composable (ModelSheetRoute?) -> Unit) {
    val motion = TroupeTheme.motion
    pages.AnimatedContent(
        modifier.clipToBounds(),
        transitionSpec = {
            val deeper = targetState != null && (initialState == null || targetState is ModelSheetRoute.Option)
            val move = motion.sheet<IntOffset>(opening = deeper)
            when {
                motion.reduced || still -> EnterTransition.None togetherWith ExitTransition.None
                deeper -> slideInHorizontally(move) { it } togetherWith slideOutHorizontally(move) { -it / 3 }
                else -> slideInHorizontally(move) { -it / 3 } togetherWith slideOutHorizontally(move) { it }
            }.also { it.targetContentZIndex = if (deeper) 1f else -1f }
        },
        contentKey = { it?.key },
    ) { Box(Modifier.fillMaxSize().background(TroupeTheme.colors.popover)) { content(it) } }
}

@Composable
private fun Root(
    picker: ModelPickerState,
    context: ContextMeter?,
    beside: Beside,
    place: ListPlace,
    bottom: Dp,
    onEvent: (ModelPickerEvent) -> Unit,
    onCompact: () -> Unit,
    onLeave: () -> Unit,
    onPage: () -> Unit,
    onLevel: (AgentOption.Choice, String) -> Unit,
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
    val searching = beside == Beside.Search
    // A search needs the room more than a line that is there again after it.
    val meter = context.takeIf { !searching }
    Column(Modifier.fillMaxSize()) {
        val room = Modifier.weight(1f).fillMaxWidth()
        val under = if (meter == null) bottom else 0.dp
        when (val list = picker.models) {
            is ModelListState.Loaded -> key(picker.agentId) {
                ModelList(
                    picker,
                    list,
                    searching,
                    place,
                    under,
                    onPick = { model ->
                        val nothing = picker.canSet(model.id) == false
                        when {
                            // The picked one again: nothing to change, so done.
                            model.id == list.currentModelId -> onEvent(if (nothing) ModelPickerEvent.Close else ModelPickerEvent.OpenModel)
                            else -> onEvent(ModelPickerEvent.SelectModel(model.id))
                        }
                        if (!nothing) onPage() else if (model.id != list.currentModelId) onLeave()
                    },
                    modifier = room,
                )
            }
            is ModelListState.Loading -> LoadingModels(list.title, room)
            is ModelListState.Failed -> Column(room.verticalScroll(rememberScrollState())) { ModelsFailed(list, picker.enabled, onEvent) }
            ModelListState.NoChoice -> Column(room.verticalScroll(rememberScrollState()).padding(bottom = under)) {
                RowNote("${picker.agentName} gives no model choice.", Modifier.padding(bottom = 8.dp))
                (picker.settings as? ModelSettings.Offered)?.let { Settings(it, picker.enabled, onEvent, onLevel) }
            }
            ModelListState.UntilStart -> RowNote("Starts on ${picker.agentName}'s default model. You can change it once the chat runs.", room)
        }
        if (meter != null) ContextRow(meter, picker.enabled, onCompact, Modifier.padding(bottom = bottom))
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
        listOf(112.dp, 80.dp, 136.dp).forEach { QuietRow(it) }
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

/** A page over the models: that of the picked one, all the values of one setting, or the agents behind the plus. */
@Composable
private fun Page(picker: ModelPickerState, page: ModelSheetRoute, touches: Int, bottom: Dp, onEvent: (ModelPickerEvent) -> Unit, onLevel: (AgentOption.Choice, String) -> Unit) {
    val scroll = rememberScrollState()
    Column(Modifier.fillMaxSize().softEdges(scroll).verticalScroll(scroll).padding(top = 4.dp, bottom = bottom)) {
        when (page) {
            ModelSheetRoute.MoreAgents -> MoreAgents(picker, onEvent)
            ModelSheetRoute.Model -> ModelPage(picker, touches, onEvent, onLevel)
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
