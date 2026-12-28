package dev.usetroupe.android.feature.projects.shell

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.zIndex
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.pressFill
import dev.usetroupe.android.core.design.travelItem

/** Home between its header and its composer. Another list takes the place of the old one in a fade; a chat that changes moves in it. */
@Composable
internal fun HomeBodyPane(
    body: HomeBody,
    canArchive: Boolean,
    onEvent: (ShellEvent) -> Unit,
    onAnswer: (chatId: String, requestId: String, allow: Boolean) -> Unit,
) {
    val motion = TroupeTheme.motion
    val places = rememberSaveableStateHolder()
    AnimatedContent(
        targetState = body,
        transitionSpec = {
            val enter = if (motion.reduced) EnterTransition.None else fadeIn(tween(TroupeDurations.PART_IN, VIEW_IN_AFTER_MS, TroupeEasing.Out))
            enter togetherWith motion.partOut
        },
        contentKey = { it.place },
        label = "home",
    ) { shown ->
        // Back in a view, its list stands where it was left.
        places.SaveableStateProvider(shown.place) { HomeBodyOf(shown, canArchive, onEvent, onAnswer) }
    }
}

/** Tells one list from another. */
private val HomeBody.place: String
    get() = when (this) {
        HomeBody.Loading -> "loading"
        is HomeBody.Away -> "away"
        is HomeBody.FirstDay -> "first day"
        is HomeBody.Empty -> "empty"
        is HomeBody.Inbox -> "inbox $filter"
        is HomeBody.Projects -> "projects"
        is HomeBody.Focus -> "focus $filter"
    }

@Composable
private fun HomeBodyOf(
    shown: HomeBody,
    canArchive: Boolean,
    onEvent: (ShellEvent) -> Unit,
    onAnswer: (chatId: String, requestId: String, allow: Boolean) -> Unit,
) = when (shown) {
    HomeBody.Loading -> Skeleton()
    is HomeBody.Away -> HomeNote("${shown.computer ?: "This computer"} is offline", "Its chats show here when it is back.") {
        TroupeButton(
            "Try again",
            onClick = { onEvent(ShellEvent.TryAgain) },
            variant = TroupeButtonVariant.Secondary,
            size = TroupeButtonSize.Phone,
            modifier = Modifier.padding(top = 16.dp),
        )
    }
    is HomeBody.FirstDay -> FirstDay(shown, onEvent)
    is HomeBody.Empty -> HomeNote(shown.title, "Write below to start one.")
    is HomeBody.Inbox -> Inbox(shown, canArchive, onEvent, onAnswer)
    is HomeBody.Projects -> ByProject(shown, canArchive, onEvent)
    is HomeBody.Focus -> Focus(shown, onEvent, onAnswer)
}

/** A replaced list has almost left when the next one comes in. */
private const val VIEW_IN_AFTER_MS = 80

@Composable
private fun Inbox(inbox: HomeBody.Inbox, canArchive: Boolean, onEvent: (ShellEvent) -> Unit, onAnswer: (String, String, Boolean) -> Unit) {
    var allWaiting by rememberSaveable { mutableStateOf(false) }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 40.dp)) {
        // The list holds on to its first item: with this one a chat that comes in on top shows, also over a label that was first.
        item(key = "top") { Spacer(Modifier.height(1.dp)) }
        inbox.groups.forEach { group ->
            val more = if (group.kind == HomeGroupKind.NeedsYou && !allWaiting) group.chats.size - WAITING_SHOWN else 0
            item(key = group.kind, contentType = "label") {
                SectionLabel(group.kind.label, travelItem(), count = group.count)
            }
            items(if (more > 0) group.chats.take(WAITING_SHOWN) else group.chats, key = { it.row.id }, contentType = { "chat" }) { chat ->
                val id = chat.row.id
                HomeChatItem(
                    chat,
                    onOpen = { onEvent(ShellEvent.SelectChat(id)) },
                    onLongClick = { onEvent(ShellEvent.OpenChatMenu(id)) },
                    onArchive = if (canArchive) ({ onEvent(ShellEvent.SetArchived(id, true)) }) else null,
                    onAnswer = { requestId, allow -> onAnswer(id, requestId, allow) },
                    modifier = travelItem().zIndex(if (chat.answered) 1f else 0f),
                )
            }
            if (more > 0) item(key = "more", contentType = "more") { MoreRow(more, { allWaiting = true }, travelItem()) }
        }
    }
}

/** The card and four more: past that, who works is off the first screen. */
private const val WAITING_SHOWN = 5

@Composable
internal fun MoreRow(count: Int, onClick: () -> Unit, modifier: Modifier) {
    Box(
        modifier
            .fillMaxWidth()
            .clickable(interactionSource = null, indication = null, role = Role.Button, onClick = onClick)
            .pressFill()
            .heightIn(min = TroupeLayout.RowOneLine)
            .padding(start = TroupeLayout.TextEdge, end = TroupeLayout.RowEnd),
        contentAlignment = Alignment.CenterStart,
    ) {
        Text("$count more", style = TroupeTheme.typography.listSecond, color = TroupeTheme.colors.mutedForeground)
    }
}

/** Two lines in the upper half of the page: why there is no list. */
@Composable
private fun HomeNote(title: String, text: String, action: @Composable () -> Unit = {}) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(start = 40.dp, end = 40.dp, top = 120.dp, bottom = 40.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(title, style = type.cardTitle, color = colors.foreground, textAlign = TextAlign.Center, modifier = Modifier.semantics { heading() })
        Text(text, style = type.body, color = colors.mutedForeground, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 4.dp))
        action()
    }
}

private data class Starter(val icon: ImageVector, val text: String)

private val ProjectStarters = listOf(
    Starter(TroupeIcons.Bug, "Find and fix a bug"),
    Starter(TroupeIcons.HelpCircle, "Explain this project"),
    Starter(TroupeIcons.ListChecks, "Plan a change first"),
)
private val QuickStarters = listOf(
    Starter(TroupeIcons.HelpCircle, "Explain what a shell command does"),
    Starter(TroupeIcons.Regex, "Write a regex that matches an email address"),
    Starter(TroupeIcons.ListChecks, "Plan a change first"),
)

@Composable
private fun FirstDay(day: HomeBody.FirstDay, onEvent: (ShellEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(top = 64.dp, bottom = 40.dp)) {
        Text(
            "What should we work on?",
            style = type.pageTitle.copy(fontSize = 24.sp, lineHeight = 30.sp, letterSpacing = (-0.4).sp),
            color = colors.foreground,
            modifier = Modifier.padding(horizontal = TroupeLayout.TextEdge).semantics { heading() },
        )
        Text(
            "Agents run on ${day.computer ?: "your computer"}. You can lock the phone, they keep going. Open Troupe to see who needs you.",
            style = type.body.copy(lineHeight = 22.sp),
            color = colors.mutedForeground,
            modifier = Modifier.padding(start = TroupeLayout.TextEdge, end = TroupeLayout.TextEdge, top = 8.dp, bottom = 18.dp),
        )
        (if (day.hasProject) ProjectStarters else QuickStarters).forEach { starter ->
            Row(
                Modifier
                    .fillMaxWidth()
                    .clickable(interactionSource = null, indication = null, role = Role.Button) { onEvent(ShellEvent.StartFromStarter(starter.text)) }
                    .pressFill()
                    .heightIn(min = TroupeLayout.SheetRow)
                    .padding(start = TroupeLayout.TextEdge, end = TroupeLayout.RowEnd, top = 6.dp, bottom = 6.dp),
                horizontalArrangement = Arrangement.spacedBy(14.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(starter.icon, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(20.dp))
                Text(starter.text, style = type.listTitle.copy(fontWeight = FontWeight.Normal), color = colors.foreground, modifier = Modifier.weight(1f))
            }
        }
    }
}

/** Seven rows where the chats will be. */
@Composable
private fun Skeleton() {
    val fill = TroupeTheme.colors.muted
    @Composable
    fun Bar(width: Int, modifier: Modifier = Modifier) =
        Box(modifier.fillMaxWidth(width / 100f).height(12.dp).background(fill, RoundedCornerShape(6.dp)))
    Column(Modifier.clearAndSetSemantics { contentDescription = "Loading" }) {
        listOf(62, 48, 71, 55, 66, 44, 58).forEach { width ->
            Column(
                Modifier
                    .heightIn(min = TroupeLayout.RowTwoLines)
                    .padding(start = TroupeLayout.TextEdge, end = TroupeLayout.RowEnd, top = 13.dp),
                verticalArrangement = Arrangement.spacedBy(9.dp),
            ) {
                Bar(width)
                Bar(width - 18, Modifier.alpha(0.6f))
            }
        }
    }
}
