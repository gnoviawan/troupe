package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme

/**
 * The three ways to add a computer. The PWA folds them into one popover form
 * (`components/HostSwitcher.tsx:751-787`) plus Settings > Remote access; a phone needs the camera,
 * the code and the address as separate screens, so this chooser names them.
 */
@Composable
fun AddHostScreen(state: AddHostUiState, onEvent: (AddHostEvent) -> Unit) {
    val colors = TroupeTheme.colors
    HostsScreenScaffold(
        title = HostsCopy.ADD_HOST_TITLE,
        onBack = { onEvent(AddHostEvent.Back) },
    ) {
        Column(
            Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                text = HostsCopy.ADD_HOST_CHOOSE_HINT,
                style = TroupeTheme.typography.body,
                color = colors.mutedForeground,
            )
            AddHostChoice(
                icon = TroupeIcons.QrCode,
                title = HostsCopy.ADD_SCAN_TITLE,
                subtitle = HostsCopy.ADD_SCAN_SUBTITLE,
                enabled = state.scanAvailable,
                onClick = { onEvent(AddHostEvent.ScanQr) },
            )
            if (!state.scanAvailable && state.scanUnavailableReason != null) {
                SettingsNotice(state.scanUnavailableReason, NoticeTone.Warning)
            }
            AddHostChoice(
                icon = TroupeIcons.KeyRound,
                title = HostsCopy.ADD_CODE_TITLE,
                subtitle = HostsCopy.ADD_CODE_SUBTITLE,
                enabled = true,
                onClick = { onEvent(AddHostEvent.EnterPairingCode) },
            )
            AddHostChoice(
                icon = TroupeIcons.Server,
                title = HostsCopy.ADD_ADDRESS_TITLE,
                subtitle = HostsCopy.ADD_ADDRESS_SUBTITLE,
                enabled = true,
                onClick = { onEvent(AddHostEvent.EnterAddress) },
            )
            if (state.error != null) FormError(state.error)
        }
    }
}

/** `ProjectStep.tsx:29-30` choice card: border, card fill, 12dp padding, 32dp glyph chip. */
@Composable
private fun AddHostChoice(
    icon: ImageVector,
    title: String,
    subtitle: String,
    enabled: Boolean,
    onClick: () -> Unit,
) {
    val colors = TroupeTheme.colors
    val shape = TroupeRadii.LgShape
    Row(
        Modifier
            .fillMaxWidth()
            .alpha(if (enabled) 1f else 0.6f)
            .clip(shape)
            .background(colors.card)
            .border(TroupeHairline.Regular, colors.border, shape)
            .then(
                if (enabled) {
                    Modifier.clickableRow(onClick)
                } else {
                    Modifier
                },
            )
            .padding(12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Box(
            Modifier.size(32.dp).clip(TroupeRadii.LgShape).background(colors.muted),
            contentAlignment = Alignment.Center,
        ) {
            Icon(icon, contentDescription = null, tint = colors.foreground.copy(alpha = 0.8f), modifier = Modifier.size(16.dp))
        }
        Column(Modifier.weight(1f)) {
            Text(title, style = TroupeTheme.typography.sheetRowTitle.copy(fontWeight = FontWeight.Medium), color = colors.foreground)
            Text(subtitle, style = TroupeTheme.typography.sheetRowSubtitle, color = colors.mutedForeground)
        }
    }
}

/** The PWA's add-host form (`HostSwitcher.tsx:751-787`) as a full screen. */
@Composable
fun ManualUrlScreen(state: ManualUrlUiState, onEvent: (ManualUrlEvent) -> Unit) {
    val colors = TroupeTheme.colors
    HostsScreenScaffold(
        title = HostsCopy.ADD_HOST_TITLE,
        onBack = { onEvent(ManualUrlEvent.Back) },
    ) {
        Column(
            Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 16.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Text(
                text = HostsCopy.ADD_HOST_HINT,
                style = TroupeTheme.typography.body,
                color = colors.mutedForeground,
            )
            HostsTextField(
                value = state.value,
                onValueChange = { onEvent(ManualUrlEvent.ValueChange(it)) },
                label = HostsCopy.ADD_HOST_FIELD_LABEL,
                placeholder = HostsCopy.ADD_HOST_PLACEHOLDER,
                keyboardType = KeyboardType.Uri,
                imeAction = ImeAction.Go,
                enabled = !state.submitting,
                onSubmit = { onEvent(ManualUrlEvent.Submit) },
            )
            if (state.error != null) FormError(state.error)
            TroupeButton(
                onClick = { onEvent(ManualUrlEvent.Submit) },
                modifier = Modifier.fillMaxWidth(),
                variant = TroupeButtonVariant.Primary,
                size = TroupeButtonSize.Touch,
                enabled = !state.submitting,
            ) {
                if (state.submitting) {
                    dev.usetroupe.android.core.design.TroupeSpinner(
                        size = 16.dp,
                        tint = androidx.compose.material3.LocalContentColor.current,
                    )
                    Spacer(Modifier.width(8.dp))
                }
                Text(HostsCopy.CONNECT, style = TroupeTheme.typography.button, color = androidx.compose.material3.LocalContentColor.current)
            }
            TroupeButton(
                text = HostsCopy.SCAN_QR_INSTEAD,
                onClick = { onEvent(ManualUrlEvent.ScanInstead) },
                modifier = Modifier.fillMaxWidth(),
                variant = TroupeButtonVariant.Ghost,
                size = TroupeButtonSize.Touch,
            )
        }
    }
}

/** The pairing secret typed by hand, for a host that cannot show a QR code on screen. */
@Composable
fun PairingCodeScreen(state: PairingCodeUiState, onEvent: (PairingCodeEvent) -> Unit) {
    val colors = TroupeTheme.colors
    HostsScreenScaffold(
        title = HostsCopy.ADD_CODE_TITLE,
        onBack = { onEvent(PairingCodeEvent.Back) },
    ) {
        Column(
            Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 16.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Text(
                text = HostsCopy.PAIRING_CODE_HINT,
                style = TroupeTheme.typography.body,
                color = colors.mutedForeground,
            )
            HostsTextField(
                value = state.code,
                onValueChange = { onEvent(PairingCodeEvent.CodeChange(it)) },
                label = HostsCopy.PAIRING_CODE_LABEL,
                placeholder = HostsCopy.PAIRING_CODE_PLACEHOLDER,
                imeAction = ImeAction.Next,
                enabled = !state.submitting,
            )
            HostsTextField(
                value = state.address,
                onValueChange = { onEvent(PairingCodeEvent.AddressChange(it)) },
                label = HostsCopy.PAIRING_ADDRESS_LABEL,
                placeholder = HostsCopy.PAIRING_ADDRESS_PLACEHOLDER,
                keyboardType = KeyboardType.Uri,
                imeAction = ImeAction.Go,
                enabled = !state.submitting,
                onSubmit = { onEvent(PairingCodeEvent.Submit) },
            )
            if (state.addressError != null) FormError(state.addressError)
            if (state.error != null) FormError(state.error)
            TroupeButton(
                onClick = { onEvent(PairingCodeEvent.Submit) },
                modifier = Modifier.fillMaxWidth(),
                variant = TroupeButtonVariant.Primary,
                size = TroupeButtonSize.Touch,
                enabled = !state.submitting,
            ) {
                if (state.submitting) {
                    dev.usetroupe.android.core.design.TroupeSpinner(
                        size = 16.dp,
                        tint = androidx.compose.material3.LocalContentColor.current,
                    )
                    Spacer(Modifier.width(8.dp))
                }
                Text(HostsCopy.CONNECT, style = TroupeTheme.typography.button, color = androidx.compose.material3.LocalContentColor.current)
            }
            TroupeButton(
                text = HostsCopy.ADD_SCAN_TITLE,
                onClick = { onEvent(PairingCodeEvent.ScanInstead) },
                modifier = Modifier.fillMaxWidth(),
                variant = TroupeButtonVariant.Ghost,
                size = TroupeButtonSize.Touch,
            )
        }
    }
}

/** A row-tap modifier with no ripple, matching the PWA's fill-only press. */
private fun Modifier.clickableRow(onClick: () -> Unit): Modifier =
    composed {
        val interaction = remember { MutableInteractionSource() }
        clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
    }
