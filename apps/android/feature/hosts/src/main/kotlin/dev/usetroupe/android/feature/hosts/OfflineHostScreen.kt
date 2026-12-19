package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.PopoverAnchor
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.fadeEnd
import dev.usetroupe.android.core.design.hairlineBottom
import dev.usetroupe.android.core.design.hairlineTop
import dev.usetroupe.android.core.design.popoverAnchor

/**
 * `components/OfflineHostScreen.tsx`: the full screen a phone shows when its host cannot be
 * reached, with the cached chats it can still read and one way back (Reconnect, or Pair again when
 * the host no longer accepts this device's key).
 *
 * The PWA has no safe-area padding because the browser supplies it; on Android the root takes the
 * system bar and cutout insets and keeps the PWA's 24dp sides and 32dp top/bottom.
 *
 * The host button opens the computer picker as a popover under it ([HostPickerPopover]), as the
 * PWA's `HostSwitcher` does here. [onPicker] returns true when an event closes the picker.
 */
@Composable
fun OfflineHostScreen(
    state: OfflineHostUiState,
    picker: HostPickerUiState = HostPickerUiState(),
    onPicker: (HostPickerEvent) -> Boolean = { true },
    onEvent: (OfflineHostEvent) -> Unit,
) {
    var pickerOpen by rememberSaveable { mutableStateOf(false) }
    val anchor = remember { PopoverAnchor() }
    Box(Modifier.fillMaxSize()) {
        OfflineHostContent(state, anchor, onOpenPicker = { pickerOpen = true }, onEvent = onEvent)
        HostPickerPopover(
            visible = pickerOpen,
            anchor = anchor,
            state = picker,
            onEvent = { event -> if (onPicker(event)) pickerOpen = false },
        )
    }
}

@Composable
private fun OfflineHostContent(
    state: OfflineHostUiState,
    anchor: PopoverAnchor,
    onOpenPicker: () -> Unit,
    onEvent: (OfflineHostEvent) -> Unit,
) {
    val colors = TroupeTheme.colors
    val insets = WindowInsets.safeDrawing.asPaddingValues()
    Column(
        Modifier
            .fillMaxSize()
            .background(colors.background)
            .verticalScroll(rememberScrollState())
            .padding(
                start = 24.dp + insets.calculateLeftPadding(androidx.compose.ui.unit.LayoutDirection.Ltr),
                end = 24.dp + insets.calculateRightPadding(androidx.compose.ui.unit.LayoutDirection.Ltr),
                top = 32.dp + insets.calculateTopPadding(),
                bottom = 32.dp + insets.calculateBottomPadding(),
            ),
    ) {
        Column(
            Modifier.fillMaxWidth().widthIn(max = 512.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Row(
                Modifier.fillMaxWidth().hairlineBottom(colors.border).padding(bottom = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Column(Modifier.weight(1f)) {
                    Text(
                        text = state.hostName,
                        style = TroupeTheme.typography.sheetTitle.copy(fontWeight = FontWeight.SemiBold),
                        color = colors.foreground,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.semantics { heading() },
                    )
                    Text(
                        text = HostsCopy.OFFLINE_SUBTITLE,
                        style = TroupeTheme.typography.caption,
                        color = colors.mutedForeground,
                    )
                }
                Box(Modifier.width(192.dp)) {
                    HostSwitcherButton(
                        label = state.activeHostLabel ?: state.hostName,
                        onClick = onOpenPicker,
                        modifier = Modifier.popoverAnchor(anchor),
                    )
                }
            }

            if (state.error != null) {
                Box(
                    Modifier
                        .fillMaxWidth()
                        .clip(TroupeRadii.MdShape)
                        .background(colors.destructive.copy(alpha = 0.1f))
                        .padding(horizontal = 12.dp, vertical = 8.dp),
                ) {
                    Text(state.error, style = TroupeTheme.typography.caption, color = colors.destructive)
                }
            }

            OfflineHostChatsSection(
                state = state.chats,
                onEvent = { onEvent(OfflineHostEvent.Chats(it)) },
            )
        }
    }
}

/** `HostSwitcherRow`'s row trigger: 40dp tall, 12dp sides, server glyph, name, chevron. */
@Composable
fun HostSwitcherButton(label: String, onClick: () -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = 44.dp)
            .clip(TroupeRadii.LgShape)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 12.dp, vertical = 6.dp)
            .semantics { contentDescription = "Switch host: $label" },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Icon(TroupeIcons.Server, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
        Text(
            text = label,
            style = TroupeTheme.typography.sheetRowTitle.copy(fontWeight = FontWeight.Medium),
            color = colors.foreground,
            maxLines = 1,
            softWrap = false,
            overflow = TextOverflow.Clip,
            modifier = Modifier.weight(1f).fadeEnd(),
        )
        Icon(TroupeIcons.ChevronDown, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
    }
}

/** `components/OfflineHostChats.tsx:77-221`: banner, cached list or in-place reader, archive note. */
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
        if (reader.messages.isEmpty()) {
            Text(
                text = HostsCopy.NO_SAVED_MESSAGES,
                style = TroupeTheme.typography.caption,
                color = colors.mutedForeground,
                modifier = Modifier.padding(horizontal = 4.dp, vertical = 8.dp),
            )
        } else {
            Column(
                Modifier
                    .fillMaxWidth()
                    .heightIn(max = 192.dp)
                    .verticalScroll(rememberScrollState())
                    .padding(end = 4.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                reader.messages.forEach { message ->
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
    }
}

/** A 6dp dot used by banners; kept local because `:core:design` has no dot primitive yet. */
@Composable
fun StatusDot(color: androidx.compose.ui.graphics.Color, size: androidx.compose.ui.unit.Dp = 6.dp) {
    Box(Modifier.size(size).background(color, CircleShape))
}
