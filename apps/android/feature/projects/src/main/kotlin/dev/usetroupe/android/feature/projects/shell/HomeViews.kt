package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.snapping.SnapPosition
import androidx.compose.foundation.gestures.snapping.rememberSnapFlingBehavior
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.LocalRowEnd
import dev.usetroupe.android.core.design.LocalTextEdge
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeTouch
import dev.usetroupe.android.core.design.pressFill
import dev.usetroupe.android.core.design.raised
import dev.usetroupe.android.core.design.travelItem
import kotlin.math.abs

/** Every project with its chats, one line each, and what changed in it. */
@Composable
internal fun ByProject(body: HomeBody.Projects, canArchive: Boolean, onEvent: (ShellEvent) -> Unit) {
    var opened by rememberSaveable { mutableStateOf(emptyList<String>()) }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 40.dp)) {
        item(key = "top") { Spacer(Modifier.height(1.dp)) }
        body.groups.forEach { group ->
            val id = group.key
            val more = if (id in opened) 0 else group.chats.size - PROJECT_CHATS
            item(key = "head $id", contentType = "head") { ProjectHead(group, onEvent, travelItem()) }
            items(if (more > 0) group.chats.take(PROJECT_CHATS) else group.chats, key = { it.id }, contentType = { "chat" }) { chat ->
                OneLineChat(chat, onEvent, travelItem(), canArchive)
            }
            if (more > 0) item(key = "more $id", contentType = "more") { MoreRow(more, { opened = opened + id }, travelItem()) }
        }
    }
}

private const val PROJECT_CHATS = 4

@Composable
private fun OneLineChat(row: ChatRowUi, onEvent: (ShellEvent) -> Unit, modifier: Modifier, canArchive: Boolean = false) = ChatRow(
    row,
    onClick = { onEvent(ShellEvent.SelectChat(row.id)) },
    onLongClick = { onEvent(ShellEvent.OpenChatMenu(row.id)) },
    modifier = modifier,
    look = ChatRowLook.OneLine,
    onArchive = if (canArchive) ({ onEvent(ShellEvent.SetArchived(row.id, true)) }) else null,
)

/** The name shows only this project, "+" starts a task in it. */
@Composable
private fun ProjectHead(group: ProjectGroup, onEvent: (ShellEvent) -> Unit, modifier: Modifier) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val filter = group.filter
    // At large text the changes go under the name: beside it they leave no room for it.
    val under = LocalDensity.current.fontScale >= 1.5f
    val changes = @Composable { group.changes?.let { Text(it.words(), style = type.meta, maxLines = 1, modifier = Modifier.padding(end = 2.dp)) } }
    Row(modifier.fillMaxWidth().padding(top = 12.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(
            Modifier
                .weight(1f)
                .then(
                    if (filter == null) {
                        Modifier
                    } else {
                        Modifier
                            .clickable(interactionSource = null, indication = null, role = Role.Button, onClickLabel = "Show only these chats") {
                                onEvent(ShellEvent.SetFilter(filter))
                            }
                            .pressFill()
                    },
                )
                .semantics(mergeDescendants = true) { heading() }
                .heightIn(min = TroupeTouch.Floor)
                .padding(start = TroupeLayout.TextEdge, end = 8.dp, top = 11.dp, bottom = 11.dp),
        ) {
            Text(
                group.name,
                style = type.listTitle.copy(fontWeight = FontWeight.SemiBold),
                color = colors.foreground,
                maxLines = if (under) 2 else 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (under) changes()
        }
        if (!under) changes()
        if (group.takesTasks) {
            TroupeIconButton(
                TroupeIcons.Plus,
                if (filter == ChatFilter.Quick) "New quick chat" else "New task in ${group.name}",
                onClick = { onEvent(ShellEvent.NewTask((filter as? ChatFilter.Project)?.id)) },
                iconSize = 20.dp,
                tint = colors.mutedForeground,
            )
        }
    }
}

/** Who waits or works, as cards side by side; the rest under them, one line each. */
@Composable
internal fun Focus(body: HomeBody.Focus, onEvent: (ShellEvent) -> Unit, onAnswer: (String, String, Boolean) -> Unit) {
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 40.dp)) {
        item(key = "top") { Spacer(Modifier.height(1.dp)) }
        if (body.cards.isNotEmpty()) item(key = "cards", contentType = "cards") { FocusCards(body.cards, onEvent, onAnswer, travelItem()) }
        body.groups.forEach { group ->
            item(key = group.kind, contentType = "label") { SectionLabel(group.kind.label, travelItem()) }
            items(group.chats, key = { it.row.id }, contentType = { "chat" }) { OneLineChat(it.row, onEvent, travelItem()) }
        }
    }
}

@Composable
private fun FocusCards(cards: List<HomeChatUi>, onEvent: (ShellEvent) -> Unit, onAnswer: (String, String, Boolean) -> Unit, modifier: Modifier) {
    val list = rememberLazyListState()
    // After a swipe back the row holds on to its first card, not to its start: one that comes in front would not show.
    val lead = cardKey(cards.first())
    var before by remember { mutableStateOf(lead) }
    SideEffect {
        if (before != lead && list.firstVisibleItemIndex == 1 && !list.isScrollInProgress && cards.any { cardKey(it) == before }) list.requestScrollToItem(0)
        before = lead
    }
    val slidIn = slidIn(cards.map(::cardKey), list)
    BoxWithConstraints(modifier.fillMaxWidth()) {
        // The next card looks in from the side.
        val width = maxWidth - 56.dp
        AsHighAsTheHighest(cards, width) {
            LazyRow(
                state = list,
                flingBehavior = rememberSnapFlingBehavior(list, SnapPosition.Start),
                contentPadding = RowPadding,
            ) {
                // The row holds on to its first item: with this one a chat that starts to wait shows.
                item(key = ROW_START) { Spacer(Modifier.width(0.5.dp)) }
                itemsIndexed(cards, key = { _, chat -> cardKey(chat) }, contentType = { _, _ -> "card" }) { at, chat ->
                    FocusCard(
                        chat,
                        first = at == 0,
                        place = at to slidIn[cardKey(chat)],
                        onOpen = { onEvent(ShellEvent.SelectChat(chat.row.id)) },
                        onLongClick = { onEvent(ShellEvent.OpenChatMenu(chat.row.id)) },
                        onAnswer = { requestId, allow -> onAnswer(chat.row.id, requestId, allow) },
                        modifier = travelItem().padding(end = 8.dp).width(width),
                    )
                }
            }
        }
    }
}

private const val ROW_START = "start"
private val RowPadding = PaddingValues(start = 8.dp, top = 4.dp, bottom = 6.dp)

/**
 * How often each card slid in under the finger at its own number: the last card was looked at and
 * went, so the one before it took its place. Another card that comes or goes is not that.
 */
@Composable
private fun slidIn(keys: List<String>, list: LazyListState): Map<String, Int> {
    val before = remember { arrayOf(keys) }
    val times = remember { mutableMapOf<String, Int>() }
    Snapshot.withoutReadObservation {
        if (before[0] != keys) {
            // The layout is still the one of the cards before.
            val seen = list.layoutInfo.run {
                val middle = (viewportStartOffset + viewportEndOffset) / 2
                visibleItemsInfo.filter { it.key != ROW_START }.minByOrNull { abs(it.offset + it.size / 2 - middle) }?.key
            }
            if (seen != null && seen !in keys) times[keys.last()] = (times[keys.last()] ?: 0) + 1
            before[0] = keys
        }
    }
    return times
}

/** [row] at the height of the highest of its [cards] from the start, so the list under it stays where it is while the row is swiped. */
@Composable
private fun AsHighAsTheHighest(cards: List<HomeChatUi>, width: Dp, row: @Composable () -> Unit) = Layout(
    contents = listOf<@Composable () -> Unit>(
        {
            // Measured and not placed. A card that works has one line to say, so it is never the highest.
            cards.filter { it.row.status != RowStatus.Working }.forEach { chat ->
                FocusCard(chat, first = false, place = null, onOpen = {}, onLongClick = {}, onAnswer = { _, _ -> }, modifier = Modifier.width(width).clearAndSetSemantics {})
            }
        },
        row,
    ),
) { (all, rows), constraints ->
    val highest = all.maxOfOrNull { it.measure(Constraints()).height } ?: 0
    val around = (RowPadding.calculateTopPadding() + RowPadding.calculateBottomPadding()).roundToPx()
    val placed = rows.single().measure(constraints.copy(minHeight = (highest + around).coerceAtMost(constraints.maxHeight)))
    layout(placed.width, placed.height) { placed.placeRelative(0, 0) }
}

/**
 * A chat that goes on working has another place, many cards away. It fades out here and in there: a
 * card that keeps its key would cross the screen, and take the row along.
 */
private fun cardKey(chat: HomeChatUi) = "${chat.row.status == RowStatus.Working} ${chat.row.id}"

@Composable
private fun FocusCard(
    chat: HomeChatUi,
    first: Boolean,
    place: Any?,
    onOpen: () -> Unit,
    onLongClick: () -> Unit,
    onAnswer: (String, Boolean) -> Unit,
    modifier: Modifier,
) {
    val row = chat.row
    val card = chat.card
    // At large text the card is higher: the buttons and what they decide about stay whole.
    val height = 192.dp * LocalDensity.current.fontScale.coerceAtLeast(1f)
    Column(modifier.heightIn(min = height).raised().padding(top = 6.dp, bottom = 12.dp), verticalArrangement = Arrangement.SpaceBetween) {
        Column {
            CompositionLocalProvider(LocalTextEdge provides TroupeLayout.RaisedInset, LocalRowEnd provides TroupeLayout.RaisedEnd) {
                ChatRow(row, onClick = onOpen, onLongClick = onLongClick, look = ChatRowLook.InWords, raised = true, carousel = true)
            }
            val words = Modifier.padding(start = TroupeLayout.RaisedInset, end = TroupeLayout.RaisedEnd, top = 1.dp)
            if (card != null) AskWords(card, words, commandLines = 3, textLines = 2) else Doing(row, words)
        }
        val end = Modifier.padding(start = TroupeLayout.RaisedInset - ButtonsOut, end = TroupeLayout.RaisedEnd, top = 12.dp)
        if (card != null) CardEnd(card, onOpen, onAnswer, end, primary = first, equal = true, place = place) else OpenButton(onOpen, first && row.status != RowStatus.Working, end)
    }
}

/** The step it is on, or why it failed. */
@Composable
private fun Doing(row: ChatRowUi, modifier: Modifier) {
    val note = row.note ?: return
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    if (row.status != RowStatus.Working) {
        Text(note, modifier, style = type.body, color = colors.foreground, maxLines = 2, overflow = TextOverflow.Ellipsis)
        return
    }
    Row(modifier, horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        TroupeSpinner(size = 14.dp)
        Text(note, style = type.control.copy(fontWeight = FontWeight.Normal), color = colors.foreground, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun OpenButton(onOpen: () -> Unit, primary: Boolean, modifier: Modifier) = ButtonRow(modifier) {
    TroupeButton(
        "Open",
        onClick = onOpen,
        variant = if (primary) TroupeButtonVariant.Primary else TroupeButtonVariant.Secondary,
        size = TroupeButtonSize.Phone,
    )
}
