package dev.usetroupe.android.feature.hosts

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.HeaderAction
import dev.usetroupe.android.core.design.ListRow
import dev.usetroupe.android.core.design.PageHeader
import dev.usetroupe.android.core.design.RaisedCard
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineBottom
import dev.usetroupe.android.core.design.hairlineTop

/**
 * The computer is offline or out of reach (a-offline): why, and one tap to a computer that works, on
 * a card; then the chats saved on this phone, which can be read but not answered.
 *
 * It takes the safe-drawing insets because it covers the workspace.
 */
@Composable
fun OfflineHostScreen(state: OfflineHostUiState, onEvent: (OfflineHostEvent) -> Unit) {
    val reader = state.chats.reader
    BackHandler(enabled = reader != null) { onEvent(OfflineHostEvent.Chats(OfflineHostChatsEvent.BackToChats)) }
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
                text = if (needsPairing) ConnectCopy.PAIR_AGAIN else ConnectCopy.RETRY,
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

/**
 * `components/OfflineHostChats.tsx:77-221` in the computer picker: banner, cached list or in-place
 * reader, archive note.
 */
@Composable
fun OfflineHostChatsSection(
    state: OfflineHostChatsUi,
    onEvent: (OfflineHostChatsEvent) -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = TroupeTheme.colors
    Column(
        modifier
            .fillMaxWidth()
            .semantics {
                contentDescription = HostsCopy.fill(HostsCopy.SAVED_CHATS_FOR, mapOf("host" to state.hostName))
            },
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        OfflineBanner(state, onEvent)

        when {
            state.reader != null -> CachedChatReader(state.reader, onEvent)
            state.loading -> Row(
                Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                TroupeSpinner(size = 12.dp)
                Text(HostsCopy.LOADING_SAVED_CHATS, style = TroupeTheme.typography.caption, color = colors.mutedForeground)
            }
            state.chats.isEmpty() -> Text(
                text = HostsCopy.NO_SAVED_CHATS,
                style = TroupeTheme.typography.caption,
                color = colors.mutedForeground,
                modifier = Modifier.padding(horizontal = 8.dp, vertical = 8.dp),
            )
            else -> CachedChatList(state.chats, onEvent)
        }

        if (state.archived != null) {
            Row(
                Modifier.fillMaxWidth().hairlineTop(colors.border).padding(top = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(
                    text = HostsCopy.ARCHIVE_LOCAL_NOTE,
                    style = TroupeTheme.typography.caption,
                    color = colors.mutedForeground,
                    modifier = Modifier.weight(1f),
                )
                TroupeButton(
                    text = if (state.archived) HostsCopy.UNARCHIVE else HostsCopy.ARCHIVE,
                    onClick = { onEvent(OfflineHostChatsEvent.ToggleArchive) },
                    variant = TroupeButtonVariant.Ghost,
                    size = TroupeButtonSize.Sm,
                    leadingIcon = if (state.archived) TroupeIcons.ArchiveRestore else TroupeIcons.Archive,
                )
            }
        }

        if (state.archiveError != null) FormError(state.archiveError)
    }
}

/** `OfflineHostChats.tsx:82-125`: the warning banner with the one recovery action. */
@Composable
private fun OfflineBanner(state: OfflineHostChatsUi, onEvent: (OfflineHostChatsEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val icon = if (state.needsPairing) TroupeIcons.KeyRound else TroupeIcons.WifiOff
    Row(
        Modifier
            .fillMaxWidth()
            .clip(TroupeRadii.LgShape)
            .border(TroupeHairline.Regular, colors.warning.copy(alpha = 0.3f), TroupeRadii.LgShape)
            .background(colors.warning.copy(alpha = 0.1f))
            .padding(horizontal = 10.dp, vertical = 8.dp),
        verticalAlignment = Alignment.Top,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Icon(
            icon,
            contentDescription = null,
            tint = colors.warning,
            modifier = Modifier.padding(top = 2.dp).size(14.dp),
        )
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
                text = HostsCopy.OFFLINE_SAVED_CHATS,
                style = TroupeTheme.typography.sheetRowTitle.copy(fontWeight = FontWeight.Medium),
                color = colors.foreground,
            )
            Text(
                text = when {
                    state.reconnecting -> HostsCopy.RECONNECTING
                    state.needsPairing ->
                        HostsCopy.fill(HostsCopy.NEEDS_PAIRING, mapOf("host" to state.hostName))
                    else -> HostsCopy.fill(HostsCopy.UNREACHABLE, mapOf("host" to state.hostName))
                },
                style = TroupeTheme.typography.sheetRowSubtitle,
                color = colors.mutedForeground,
            )
        }
        TroupeButton(
            onClick = { onEvent(OfflineHostChatsEvent.Reconnect) },
            variant = TroupeButtonVariant.Secondary,
            size = TroupeButtonSize.Touch,
            enabled = !state.reconnecting,
            modifier = Modifier.align(Alignment.CenterVertically),
        ) {
            val tint = LocalContentColor.current
            when {
                state.reconnecting -> TroupeSpinner(size = 12.dp, tint = tint)
                state.needsPairing -> Icon(TroupeIcons.KeyRound, contentDescription = null, tint = tint, modifier = Modifier.size(12.dp))
                else -> Icon(TroupeIcons.RefreshCw, contentDescription = null, tint = tint, modifier = Modifier.size(12.dp))
            }
            Spacer(Modifier.width(4.dp))
            Text(
                text = when {
                    state.reconnecting -> HostsCopy.RECONNECTING
                    state.needsPairing -> HostsCopy.PAIR_AGAIN
                    else -> HostsCopy.RECONNECT
                },
                style = TroupeTheme.typography.button,
                color = tint,
                maxLines = 1,
            )
        }
    }
}

@Composable
private fun CachedChatList(chats: List<CachedChatUi>, onEvent: (OfflineHostChatsEvent) -> Unit) {
    val colors = TroupeTheme.colors
    Column(
        Modifier
            .fillMaxWidth()
            .heightIn(max = 192.dp)
            .verticalScroll(rememberScrollState())
            .semantics { contentDescription = HostsCopy.CACHED_CHATS },
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        chats.forEach { chat ->
            Row(
                Modifier
                    .fillMaxWidth()
                    .clip(TroupeRadii.LgShape)
                    .clickable(role = Role.Button) { onEvent(OfflineHostChatsEvent.OpenChat(chat.id)) }
                    .padding(horizontal = 8.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Column(Modifier.weight(1f)) {
                    FadingLine(chat.title, colors.foreground, weight = FontWeight.Medium)
                    if (chat.preview.isNotEmpty()) {
                        FadingLine(chat.preview, colors.mutedForeground, style = TroupeTheme.typography.sheetRowSubtitle)
                    }
                }
                if (chat.ageLabel.isNotEmpty()) {
                    Text(
                        text = chat.ageLabel,
                        style = TroupeTheme.typography.numeric,
                        color = colors.mutedForeground,
                        maxLines = 1,
                    )
                }
            }
        }
    }
}

/** `OfflineHostChats.tsx:129-167`: the read-only transcript of one cached chat. */
@Composable
private fun CachedChatReader(reader: CachedChatReaderUi?, onEvent: (OfflineHostChatsEvent) -> Unit) {
    val colors = TroupeTheme.colors
    if (reader == null) return
    Column(
        Modifier
            .fillMaxWidth()
            .clip(TroupeRadii.LgShape)
            .border(TroupeHairline.Regular, colors.border, TroupeRadii.LgShape)
            .background(colors.card)
            .padding(8.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(
            Modifier.fillMaxWidth().hairlineBottom(colors.border).padding(bottom = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            TroupeButton(
                onClick = { onEvent(OfflineHostChatsEvent.BackToChats) },
                variant = TroupeButtonVariant.Ghost,
                size = TroupeButtonSize.Sm,
            ) {
                Icon(TroupeIcons.ArrowLeft, contentDescription = null, tint = LocalContentColor.current, modifier = Modifier.size(12.dp))
                Spacer(Modifier.width(4.dp))
                Text(HostsCopy.BACK, style = TroupeTheme.typography.button, color = LocalContentColor.current)
            }
            Text(
                text = reader.title,
                style = TroupeTheme.typography.sheetRowTitle.copy(fontWeight = FontWeight.Medium),
                color = colors.foreground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
        }
        CachedMessages(reader.messages, Modifier.heightIn(max = 192.dp).verticalScroll(rememberScrollState()).padding(end = 4.dp))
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
