package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme

/**
 * The drawer's Chats list (`MobileRecentsList`, `components/mobile/MobileRecentsList.tsx:390-735`):
 * group headings, 44dp pill rows with a 12dp agent glyph, the title, the status glyphs, the created
 * time and a ⋯ that is always visible on touch; then the pinned Quick chats heading, the empty
 * message and `Load more`.
 */
@Composable
fun DrawerChatList(
    model: ChatListModel,
    nowMs: Long,
    moreChats: Int,
    onEvent: (ShellEvent) -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = TroupeTheme.colors
    Column(modifier.fillMaxWidth().padding(horizontal = 8.dp).padding(bottom = 8.dp)) {
        model.emptyMessage?.let { message ->
            EmptyListMessage(message)
        }
        model.sections.forEach { section ->
            if (section.group == ChatGroup.QuickChats) {
                QuickChatsHeading(onNewQuickChat = { onEvent(ShellEvent.NewQuickChat) })
            } else {
                GroupHeading(section.group.label)
            }
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                section.chats.forEach { chat ->
                    ChatRow(chat = chat, nowMs = nowMs, onEvent = onEvent)
                }
            }
        }
        if (model.showQuickChatsHeading) {
            QuickChatsHeading(onNewQuickChat = { onEvent(ShellEvent.NewQuickChat) })
        }
        if (moreChats > 0) {
            val interaction = remember { MutableInteractionSource() }
            Box(
                Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 8.dp, vertical = 8.dp)
                    .heightIn(min = 44.dp)
                    .background(pressedRowFill(interaction), TroupeRadii.Full)
                    .clickable(
                        interactionSource = interaction,
                        indication = null,
                        role = Role.Button,
                        onClick = { onEvent(ShellEvent.LoadMoreChats) },
                    ),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = "Load more ($moreChats more)",
                    style = TroupeTheme.typography.numeric,
                    color = colors.mutedForeground,
                )
            }
        }
    }
}

/** `h3.label-group`: 15/21 medium on a phone, 16dp sides, 12dp top, 4dp bottom. */
@Composable
private fun GroupHeading(label: String, modifier: Modifier = Modifier.fillMaxWidth()) {
    Text(
        text = label,
        style = groupLabelStyle(),
        color = TroupeTheme.colors.mutedForeground,
        modifier = modifier
            .padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 4.dp)
            .semantics { heading() },
    )
}

/**
 * The Quick chats heading with its + (`MobileRecentsList.tsx:414-431`): the group heading beside
 * a 44dp + that sits 8dp down (`mt-2`), both centred in a row 8dp from the right.
 */
@Composable
private fun QuickChatsHeading(onNewQuickChat: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().padding(end = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        GroupHeading(ChatGroup.QuickChats.label, Modifier.weight(1f))
        TroupeIconButton(
            icon = TroupeIcons.Plus,
            contentDescription = "New quick chat",
            onClick = onNewQuickChat,
            modifier = Modifier.padding(top = 8.dp),
            iconSize = 16.dp,
        )
    }
}

@Composable
private fun EmptyListMessage(message: String) {
    Box(
        Modifier.fillMaxWidth().heightIn(min = 520.dp).padding(horizontal = 16.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = message,
            style = TroupeTheme.typography.body,
            color = TroupeTheme.colors.mutedForeground,
            textAlign = TextAlign.Center,
        )
    }
}

/**
 * One chat row. The active chat fills `secondary`; every other row fills `foreground` at 8% while
 * pressed. A long press opens the row actions, the same as the always-visible ⋯.
 */
@Composable
private fun ChatRow(
    chat: ChatEntry,
    nowMs: Long,
    onEvent: (ShellEvent) -> Unit,
) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val time = formatChatCreatedTime(chat.createdAt, nowMs)
    val open = { onEvent(ShellEvent.SelectChat(chat.id)) }
    val actions = { onEvent(ShellEvent.OpenChatActions(chat.id)) }
    val rowLabel = listOfNotNull(
        chat.titleOrFallback,
        chat.startedByLabel,
        chat.status.labelOrNull(),
        if (time.isNotEmpty()) "created $time" else null,
    ).joinToString(", ")

    Box(Modifier.fillMaxWidth()) {
        Row(
            Modifier
                .testTag("chat-row")
                .fillMaxWidth()
                .heightIn(min = 44.dp)
                .background(
                    if (chat.active) colors.secondary else pressedRowFill(interaction),
                    TroupeRadii.Full,
                )
                .pointerInput(chat.id) {
                    detectTapGestures(
                        onTap = { open() },
                        onLongPress = { actions() },
                    )
                }
                .semantics(mergeDescendants = true) {
                    contentDescription = rowLabel
                    role = Role.Button
                    onClick(label = "Open chat") {
                        open()
                        true
                    }
                    onLongClick(label = "Chat actions") {
                        actions()
                        true
                    }
                }
                .padding(start = 16.dp, end = 48.dp, top = 8.dp, bottom = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(
                TroupeIcons.Bot,
                contentDescription = null,
                tint = colors.mutedForeground,
                modifier = Modifier.size(12.dp),
            )
            Spacer(Modifier.width(12.dp))
            if (chat.startedByLabel != null) {
                Column(Modifier.weight(1f)) {
                    Text(
                        text = chat.titleOrFallback,
                        style = TroupeTheme.typography.field,
                        color = colors.foreground,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = chat.startedByLabel,
                        style = TroupeTheme.typography.caption,
                        color = colors.mutedForeground,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            } else {
                Text(
                    text = chat.titleOrFallback,
                    style = TroupeTheme.typography.field,
                    color = colors.foreground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
            }
            Spacer(Modifier.width(4.dp))
            ChatStatusGlyphs(chat.status)
            if (time.isNotEmpty()) {
                Spacer(Modifier.width(4.dp))
                Text(
                    text = time,
                    style = TroupeTheme.typography.numeric,
                    color = colors.mutedForeground,
                    maxLines = 1,
                )
            }
        }
        TroupeIconButton(
            icon = TroupeIcons.MoreHorizontal,
            contentDescription = "More actions for ${chat.titleOrFallback}",
            onClick = actions,
            iconSize = 16.dp,
            tint = colors.mutedForeground,
            modifier = Modifier.align(Alignment.CenterEnd).padding(end = 4.dp),
        )
    }
}

/** An idle row shows only its time; a failed row adds a red dot first (`MobileRecentsList.tsx:145-167`). */
@Composable
private fun ChatStatusGlyphs(status: ChatStatus) {
    val colors = TroupeTheme.colors
    when (status) {
        ChatStatus.Idle -> Unit
        ChatStatus.Failed -> Box(
            Modifier
                .size(14.dp)
                .semantics { contentDescription = "Failed" },
            contentAlignment = Alignment.Center,
        ) {
            Box(Modifier.size(8.dp).background(colors.destructive, TroupeRadii.Full))
        }
        ChatStatus.Running -> Box(Modifier.semantics { contentDescription = "Running" }) {
            TroupeSpinner(size = 12.dp, tint = colors.primary)
        }
        ChatStatus.NeedsYou -> Row(
            Modifier
                .background(colors.warning.copy(alpha = 0.10f), RoundedCornerShape(TroupeRadii.Md))
                .padding(horizontal = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.size(6.dp).background(colors.warning, TroupeRadii.Full))
            Text(
                text = "Needs you",
                style = TroupeTheme.typography.caption.copy(fontWeight = FontWeight.Medium),
                color = colors.warning,
                maxLines = 1,
            )
        }
        ChatStatus.Unread -> Row(
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.size(6.dp).background(colors.foreground, TroupeRadii.Full))
            Text(
                text = "New",
                style = TroupeTheme.typography.caption.copy(fontWeight = FontWeight.Medium),
                color = colors.foreground,
                maxLines = 1,
            )
        }
    }
}

/** The spoken status of a row (`rowAriaLabel`). */
private fun ChatStatus.labelOrNull(): String? = when (this) {
    ChatStatus.Idle -> null
    ChatStatus.Running -> "Running"
    ChatStatus.NeedsYou -> "Needs you"
    ChatStatus.Unread -> "New activity"
    ChatStatus.Failed -> "Failed"
}
