package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.HeaderAction
import dev.usetroupe.android.core.design.ListRow
import dev.usetroupe.android.core.design.PageHeader
import dev.usetroupe.android.core.design.RaisedCard
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.SystemBackHandler
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme

/**
 * The computer is offline or out of reach (a-offline): why, and one tap to a computer that works, on
 * a card; then the chats saved on this phone, which can be read but not answered.
 *
 * It takes the safe-drawing insets because it covers the workspace.
 */
@Composable
fun OfflineHostScreen(state: OfflineHostUiState, onEvent: (OfflineHostEvent) -> Unit) {
    val reader = state.chats.reader
    SystemBackHandler(enabled = reader != null) { onEvent(OfflineHostEvent.Chats(OfflineHostChatsEvent.BackToChats)) }
    Column(Modifier.fillMaxSize().background(TroupeTheme.colors.background).windowInsetsPadding(WindowInsets.safeDrawing)) {
        if (reader != null) {
            PageHeader(
                reader.title,
                onBack = { onEvent(OfflineHostEvent.Chats(OfflineHostChatsEvent.BackToChats)) },
                line = ConnectCopy.READ_ONLY,
            )
            CachedMessages(
                reader.messages,
                Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = TroupeLayout.RowEnd, vertical = 8.dp),
            )
        } else {
            val seen = (state.why as? OfflineWhy.Offline)?.lastSeenLabel
            PageHeader(
                state.hostName,
                line = seen?.let(ConnectCopy::lastSeen) ?: ConnectCopy.NOT_CONNECTED,
                lineDot = TroupeTheme.colors.mutedForeground.copy(alpha = 0.6f),
            ) {
                HeaderAction(
                    if (state.logCopied) TroupeIcons.Check else TroupeIcons.Copy,
                    if (state.logCopied) ConnectCopy.COPIED else HostsCopy.COPY_CONNECTION_LOG,
                    { onEvent(OfflineHostEvent.CopyLog) },
                )
            }
            Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(top = 4.dp, bottom = 24.dp)) {
                WhyCard(state, onEvent)
                if (state.error != null) FormError(state.error, Modifier.padding(horizontal = TroupeLayout.TextEdge, vertical = 8.dp))
                SectionLabel(ConnectCopy.SAVED_ON_PHONE, end = ConnectCopy.READ_ONLY)
                SavedChats(state.chats) { onEvent(OfflineHostEvent.Chats(OfflineHostChatsEvent.OpenChat(it))) }
            }
        }
    }
}

@Composable
private fun WhyCard(state: OfflineHostUiState, onEvent: (OfflineHostEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val host = state.hostName
    val why = state.why
    val needsPairing = why is OfflineWhy.NeedsPairing
    val icon = when (why) {
        is OfflineWhy.Offline -> TroupeIcons.Plug
        is OfflineWhy.CantReach -> TroupeIcons.WifiOff
        OfflineWhy.NeedsPairing -> TroupeIcons.KeyRound
        is OfflineWhy.Refused -> TroupeIcons.ShieldAlert
    }
    val title = when (why) {
        is OfflineWhy.Offline -> ConnectCopy.isOffline(host)
        is OfflineWhy.CantReach -> ConnectCopy.cantReach(host)
        OfflineWhy.NeedsPairing -> ConnectCopy.needsPairing(host)
        is OfflineWhy.Refused -> ConnectCopy.refused(host)
    }
    val detail = when (why) {
        is OfflineWhy.Offline -> ConnectCopy.offlineBody(host)
        is OfflineWhy.CantReach -> why.reason ?: ConnectCopy.NOT_ANSWERING
        OfflineWhy.NeedsPairing -> ConnectCopy.KEY_NOT_ACCEPTED
        is OfflineWhy.Refused -> why.message
    }
    val switchTo = state.switchTo
    RaisedCard(padding = PaddingValues(start = 14.dp, end = 14.dp, top = 14.dp, bottom = 12.dp)) {
        Row(
            Modifier.padding(horizontal = 6.dp).semantics { liveRegion = LiveRegionMode.Polite },
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Icon(icon, contentDescription = null, tint = if (needsPairing) colors.warning else colors.mutedForeground, modifier = Modifier.size(18.dp))
            Text(
                text = title,
                style = TroupeTheme.typography.listTitle.copy(fontWeight = FontWeight.Medium),
                color = colors.foreground,
                modifier = Modifier.semantics { heading() },
            )
        }
        Text(
            detail,
            style = TroupeTheme.typography.listSecond.copy(lineHeight = 20.sp),
            color = colors.mutedForeground,
            modifier = Modifier.padding(start = 6.dp, end = 6.dp, top = 4.dp, bottom = 12.dp),
        )
        ButtonRow {
            if (switchTo != null) {
                TroupeButton(ConnectCopy.switchTo(switchTo.name), { onEvent(OfflineHostEvent.SwitchHost(switchTo.id)) }, size = TroupeButtonSize.Phone)
            }
            TroupeButton(
                text = if (needsPairing) ConnectCopy.PAIR_AGAIN else ConnectCopy.TRY_AGAIN,
                onClick = { onEvent(if (needsPairing) OfflineHostEvent.PairAgain else OfflineHostEvent.Retry) },
                variant = if (switchTo == null) TroupeButtonVariant.Primary else TroupeButtonVariant.Secondary,
                size = TroupeButtonSize.Phone,
            )
            if (switchTo == null) {
                TroupeButton(
                    text = ConnectCopy.SWITCH_COMPUTER,
                    onClick = { onEvent(OfflineHostEvent.SwitchComputer) },
                    variant = TroupeButtonVariant.Secondary,
                    size = TroupeButtonSize.Phone,
                )
            }
        }
    }
}

@Composable
private fun SavedChats(state: OfflineHostChatsUi, onOpen: (String) -> Unit) = when {
    state.loading -> RowNote(HostsCopy.LOADING_SAVED_CHATS)
    state.chats.isEmpty() -> RowNote(HostsCopy.NO_SAVED_CHATS)
    else -> Column {
        state.chats.forEach { chat ->
            ListRow(chat.title, { onOpen(chat.id) }, meta = chat.ageLabel.ifEmpty { null }, quiet = chat.preview.ifEmpty { null })
        }
    }
}

@Composable
private fun CachedMessages(messages: List<CachedMessageUi>, modifier: Modifier) {
    val colors = TroupeTheme.colors
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        if (messages.isEmpty()) {
            Text(
                text = HostsCopy.NO_SAVED_MESSAGES,
                style = TroupeTheme.typography.caption,
                color = colors.mutedForeground,
                modifier = Modifier.padding(horizontal = 4.dp, vertical = 8.dp),
            )
        }
        messages.forEach { message ->
            val user = message.role == CachedRole.User
            Column(
                Modifier
                    .fillMaxWidth()
                    .clip(TroupeRadii.MdShape)
                    .background(if (user) colors.foreground.copy(alpha = 0.06f) else colors.background)
                    .padding(horizontal = 8.dp, vertical = 6.dp),
            ) {
                Text(
                    text = if (user) HostsCopy.YOU else HostsCopy.AGENT,
                    style = TroupeTheme.typography.caption.copy(fontWeight = FontWeight.Medium),
                    color = colors.mutedForeground,
                    modifier = Modifier.padding(bottom = 2.dp),
                )
                Text(
                    text = message.text,
                    style = TroupeTheme.typography.body,
                    color = if (user) colors.foreground else colors.secondaryForeground,
                )
            }
        }
    }
}
