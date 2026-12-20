package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme

/**
 * Add a computer (a-add-computer): pick by what is in front of you. "It has a screen" needs no
 * typing, "It's a server" hands over the request command, "I have a link" takes a pairing link or
 * code ([PairingEntry], state in [entry]). Scanning stays at the bottom of every tab.
 */
@Composable
fun AddHostScreen(
    state: AddHostUiState,
    entry: PairingCodeUiState,
    onEvent: (AddHostEvent) -> Unit,
    onEntry: (PairingCodeEvent) -> Unit,
) {
    ConnectScaffold(
        topBar = {
            ConnectBackButton { onEvent(AddHostEvent.Back) }
            ConnectTopBarTitle(ConnectCopy.ADD_TITLE)
        },
        footer = {
            if (state.scanAvailable) ScanHintCard()
            if (state.tab == AddComputerTab.Link) {
                ConnectButton(entry, onEntry)
                if (state.scanAvailable) {
                    GateButton(
                        text = ConnectCopy.SCAN_QR,
                        onClick = { onEvent(AddHostEvent.ScanQr) },
                        variant = TroupeButtonVariant.Secondary,
                        leadingIcon = TroupeIcons.QrCode,
                    )
                }
            } else if (state.scanAvailable) {
                GateButton(
                    text = ConnectCopy.SCAN_QR,
                    onClick = { onEvent(AddHostEvent.ScanQr) },
                    leadingIcon = TroupeIcons.QrCode,
                )
            }
        },
        contentPadding = PaddingValues(0.dp),
    ) {
        AddComputerTabs(
            selected = state.tab,
            onSelect = { onEvent(AddHostEvent.SelectTab(it)) },
            modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 6.dp),
        )
        Column(Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, top = 16.dp, bottom = 16.dp)) {
            when (state.tab) {
                AddComputerTab.Screen -> ScreenTab(state.login, state.watching, onEvent)
                AddComputerTab.Server -> ServerTab(state.login, onEvent)
                AddComputerTab.Link -> {
                    PairingEntry(entry, onEntry)
                    Spacer(Modifier.height(12.dp))
                    Text(ConnectCopy.LINK_NOTE, style = connectBodyStyle(), color = TroupeTheme.colors.mutedForeground)
                }
            }
        }
    }
}

@Composable
private fun ScreenTab(login: String?, watching: Boolean, onEvent: (AddHostEvent) -> Unit) {
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(18.dp)) {
        StepRow(1) {
            StepText(ConnectCopy.STEP_INSTALL)
            CommandRow(
                text = ConnectCopy.DOWNLOAD_URL,
                icon = TroupeIcons.Upload,
                actionLabel = ConnectCopy.SHARE_DOWNLOAD,
                onAction = { onEvent(AddHostEvent.ShareDownload) },
            )
        }
        StepRow(2) { StepText(ConnectCopy.stepSignIn(login)) }
        StepRow(3) { StepText(ConnectCopy.STEP_APPEARS) }
    }
    if (watching) WatchingRow(ConnectCopy.watching(login), Modifier.padding(start = 36.dp, top = 22.dp))
}

@Composable
private fun ServerTab(login: String?, onEvent: (AddHostEvent) -> Unit) {
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(18.dp)) {
        StepRow(1) {
            StepText(ConnectCopy.STEP_SERVER_RUN)
            CommandRow(
                text = ConnectCopy.serverCommand(login),
                icon = TroupeIcons.Copy,
                actionLabel = ConnectCopy.COPY_COMMAND,
                onAction = { onEvent(AddHostEvent.CopyServerCommand) },
                confirmCopy = true,
            )
        }
        StepRow(2) { StepText(ConnectCopy.STEP_SERVER_APPROVE) }
    }
}

/** "Troupe already open on it?": where the QR code lives on the computer. */
@Composable
private fun ScanHintCard() {
    val colors = TroupeTheme.colors
    GateCard(Modifier.padding(bottom = 4.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Icon(TroupeIcons.Zap, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(20.dp))
            Column(Modifier.weight(1f)) {
                Text(
                    text = ConnectCopy.SCAN_CARD_TITLE,
                    style = TroupeTheme.typography.body.copy(fontWeight = FontWeight.Medium),
                    color = colors.foreground,
                )
                Text(ConnectCopy.SCAN_CARD_BODY, style = connectBodyStyle(), color = colors.mutedForeground)
            }
        }
    }
}

/**
 * The three tabs as one segmented track. The chosen one takes a 10% foreground fill; nothing else
 * marks it (no tick, no colour).
 */
@Composable
private fun AddComputerTabs(selected: AddComputerTab, onSelect: (AddComputerTab) -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val tabs = listOf(
        AddComputerTab.Screen to ConnectCopy.TAB_SCREEN,
        AddComputerTab.Server to ConnectCopy.TAB_SERVER,
        AddComputerTab.Link to ConnectCopy.TAB_LINK,
    )
    Row(
        modifier
            .fillMaxWidth()
            .clip(TroupeRadii.XlShape)
            .background(colors.secondary)
            .padding(3.dp)
            .selectableGroup(),
        horizontalArrangement = Arrangement.spacedBy(3.dp),
    ) {
        tabs.forEach { (tab, label) ->
            val active = tab == selected
            Box(
                Modifier
                    .weight(1f)
                    .heightIn(min = 44.dp)
                    .clip(TroupeRadii.LgShape)
                    .background(if (active) colors.foreground.copy(alpha = 0.10f) else colors.foreground.copy(alpha = 0f))
                    .selectable(selected = active, role = Role.Tab, onClick = { onSelect(tab) })
                    .padding(horizontal = 6.dp, vertical = 8.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = label,
                    style = TroupeTheme.typography.caption.copy(fontWeight = FontWeight.Medium),
                    color = if (active) colors.foreground else colors.mutedForeground,
                    textAlign = TextAlign.Center,
                    maxLines = 2,
                )
            }
        }
    }
}

/**
 * Pair with a code (a-pair-code, adapted): this phone pairs with the pairing link or code from
 * Remote access › Connect a device. "Connect" sits above the keyboard.
 */
@Composable
fun PairingCodeScreen(state: PairingCodeUiState, onEvent: (PairingCodeEvent) -> Unit) {
    ConnectScaffold(
        topBar = {
            ConnectBackButton { onEvent(PairingCodeEvent.Back) }
            ConnectTopBarTitle(ConnectCopy.PAIR_TITLE)
        },
        footer = {
            ConnectButton(state, onEvent)
            TroupeButton(
                text = ConnectCopy.SCAN_INSTEAD,
                onClick = { onEvent(PairingCodeEvent.ScanInstead) },
                modifier = Modifier.fillMaxWidth(),
                variant = TroupeButtonVariant.Ghost,
                size = TroupeButtonSize.Touch,
                leadingIcon = TroupeIcons.QrCode,
            )
        },
    ) {
        Spacer(Modifier.height(8.dp))
        StepRow(1) { StepText(ConnectCopy.PAIR_STEP_OPEN) }
        Spacer(Modifier.height(20.dp))
        StepRow(2) { PairingEntry(state, onEvent) }
    }
}

@Composable
private fun ConnectButton(state: PairingCodeUiState, onEvent: (PairingCodeEvent) -> Unit) {
    GateButton(
        text = ConnectCopy.CONNECT,
        onClick = { onEvent(PairingCodeEvent.Submit) },
        enabled = !state.submitting,
        busy = state.submitting,
    )
}

/**
 * The one field that takes a pairing link, a pairing code or an address, with Paste. A bare code
 * also needs the computer's address ([PairingCodeUiState.askAddress]). At most one error shows,
 * under the field it belongs to.
 */
@Composable
fun PairingEntry(state: PairingCodeUiState, onEvent: (PairingCodeEvent) -> Unit, modifier: Modifier = Modifier) {
    @Suppress("DEPRECATION")
    val clipboard = LocalClipboardManager.current
    val addressError = if (state.error == null) state.addressError else null
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        FieldLabel(ConnectCopy.ENTRY_LABEL)
        HostsTextField(
            value = state.value,
            onValueChange = { onEvent(PairingCodeEvent.ValueChange(it)) },
            label = ConnectCopy.ENTRY_LABEL,
            placeholder = ConnectCopy.ENTRY_PLACEHOLDER,
            enabled = !state.submitting,
            keyboardType = KeyboardType.Uri,
            imeAction = ImeAction.Go,
            onSubmit = { onEvent(PairingCodeEvent.Submit) },
            trailing = {
                TroupeIconButton(
                    icon = TroupeIcons.ClipboardPaste,
                    contentDescription = ConnectCopy.PASTE,
                    onClick = {
                        val pasted = clipboard.getText()?.text?.trim().orEmpty()
                        if (pasted.isNotEmpty()) onEvent(PairingCodeEvent.ValueChange(pasted))
                    },
                    enabled = !state.submitting,
                    size = 44.dp,
                    iconSize = 20.dp,
                    tint = TroupeTheme.colors.mutedForeground,
                )
            },
        )
        if (state.error != null) FormError(state.error)
        if (state.askAddress) {
            FieldLabel(ConnectCopy.ADDRESS_LABEL, Modifier.padding(top = 8.dp))
            HostsTextField(
                value = state.address,
                onValueChange = { onEvent(PairingCodeEvent.AddressChange(it)) },
                label = ConnectCopy.ADDRESS_LABEL,
                placeholder = ConnectCopy.ADDRESS_PLACEHOLDER,
                enabled = !state.submitting,
                keyboardType = KeyboardType.Uri,
                imeAction = ImeAction.Go,
                onSubmit = { onEvent(PairingCodeEvent.Submit) },
            )
            if (addressError != null) FormError(addressError)
        }
    }
}

/** A field's visible label; the field itself carries it for screen readers. */
@Composable
private fun FieldLabel(text: String, modifier: Modifier = Modifier) {
    Text(
        text = text,
        style = TroupeTheme.typography.body.copy(fontWeight = FontWeight.Medium),
        color = TroupeTheme.colors.foreground,
        modifier = modifier.clearAndSetSemantics {},
    )
}
