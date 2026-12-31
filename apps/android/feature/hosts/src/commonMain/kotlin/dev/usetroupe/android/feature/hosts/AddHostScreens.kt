package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.Segment
import dev.usetroupe.android.core.design.SegmentOption
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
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
        title = ConnectCopy.ADD_TITLE,
        onBack = { onEvent(AddHostEvent.Back) },
        footer = {
            if (state.scanAvailable) {
                Text(
                    emphasized(ConnectCopy.SCAN_HINT_ADD),
                    style = connectBodyStyle(),
                    color = TroupeTheme.colors.mutedForeground,
                    modifier = Modifier.padding(horizontal = 8.dp).padding(bottom = 2.dp),
                )
            }
            val link = state.tab == AddComputerTab.Link
            if (link) ConnectButton(entry, onEntry)
            if (state.scanAvailable) {
                GateButton(
                    text = ConnectCopy.SCAN_QR,
                    onClick = { onEvent(AddHostEvent.ScanQr) },
                    variant = if (link) TroupeButtonVariant.Secondary else TroupeButtonVariant.Primary,
                    leadingIcon = TroupeIcons.QrCode,
                )
            }
        },
        contentPadding = PaddingValues(0.dp),
    ) {
        Segment(TABS, state.tab, { onEvent(AddHostEvent.SelectTab(it)) }, ConnectCopy.ADD_TITLE, Modifier.padding(horizontal = FormEdge, vertical = 4.dp), wrap = true)
        val steps = Modifier.padding(start = TroupeLayout.TextEdge, end = TroupeLayout.TextEdge, top = 16.dp, bottom = 16.dp)
        when (state.tab) {
            AddComputerTab.Screen -> Column(steps) { ScreenTab(state.login, state.watching, onEvent) }
            AddComputerTab.Server -> Column(steps) { ServerTab(state.login, onEvent) }
            AddComputerTab.Link -> {
                PairingEntry(entry, onEntry)
                FieldNote(ConnectCopy.LINK_NOTE)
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

private val TABS = listOf(
    SegmentOption(AddComputerTab.Screen, ConnectCopy.TAB_SCREEN),
    SegmentOption(AddComputerTab.Server, ConnectCopy.TAB_SERVER),
    SegmentOption(AddComputerTab.Link, ConnectCopy.TAB_LINK),
)

/**
 * Pair with a code (a-pair-code, adapted): this phone pairs with the pairing link or code from
 * Remote access › Connect a device. "Connect" sits above the keyboard.
 */
@Composable
fun PairingCodeScreen(state: PairingCodeUiState, onEvent: (PairingCodeEvent) -> Unit) {
    ConnectScaffold(
        title = ConnectCopy.PAIR_TITLE,
        onBack = { onEvent(PairingCodeEvent.Back) },
        footer = {
            ConnectButton(state, onEvent)
            if (state.scanAvailable) {
                GateButton(
                    text = ConnectCopy.SCAN_INSTEAD,
                    onClick = { onEvent(PairingCodeEvent.ScanInstead) },
                    variant = TroupeButtonVariant.Secondary,
                    leadingIcon = TroupeIcons.QrCode,
                )
            }
        },
        contentPadding = PaddingValues(0.dp),
    ) {
        ConnectBody(ConnectCopy.PAIR_STEP_OPEN, Modifier.padding(horizontal = TroupeLayout.TextEdge).padding(bottom = 4.dp))
        PairingEntry(state, onEvent)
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
    Column(modifier.fillMaxWidth().padding(horizontal = FormEdge)) {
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
        if (state.error != null) FieldError(state.error)
        if (state.askAddress) {
            FieldLabel(ConnectCopy.ADDRESS_LABEL)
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
            if (addressError != null) FieldError(addressError)
        }
    }
}

/** A field's visible label; the field itself carries it for screen readers. */
@Composable
private fun FieldLabel(text: String) {
    Text(
        text = text,
        style = TroupeTheme.typography.control,
        color = TroupeTheme.colors.foreground,
        modifier = Modifier.padding(start = 8.dp, end = 8.dp, top = 12.dp, bottom = 6.dp).clearAndSetSemantics {},
    )
}

@Composable
private fun FieldError(text: String) = FormError(text, Modifier.padding(start = 8.dp, end = 8.dp, top = 6.dp))

/** What to know about the field above it. */
@Composable
private fun FieldNote(text: String) = Text(
    text,
    style = TroupeTheme.typography.meta.copy(lineHeight = 18.sp),
    color = TroupeTheme.colors.mutedForeground,
    modifier = Modifier.padding(start = TroupeLayout.TextEdge, end = TroupeLayout.TextEdge, top = 6.dp),
)
