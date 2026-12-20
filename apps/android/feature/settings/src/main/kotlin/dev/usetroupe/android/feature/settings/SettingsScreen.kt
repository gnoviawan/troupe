package dev.usetroupe.android.feature.settings

import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineBottom
import dev.usetroupe.android.core.design.troupeShadow

data class SettingsUiState(val allowCleartextDirect: Boolean = false)

sealed interface SettingsEvent {
    data object Back : SettingsEvent

    data class AllowCleartextDirect(val allowed: Boolean) : SettingsEvent
}

object SettingsCopy {
    const val TITLE = "Settings"
    const val BACK = "Back"
    const val CONNECTIONS = "Connections"
    const val ALLOW_CLEARTEXT = "Allow plain LAN connections"
    const val ALLOW_CLEARTEXT_DETAIL =
        "Connect to computers at http:// addresses on your own network. These connections are not encrypted."
}

/**
 * The app's settings. It holds the connection switches today; the rest of the PWA's settings
 * sheet joins it later.
 */
@Composable
fun SettingsScreen(state: SettingsUiState, onEvent: (SettingsEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val insets = WindowInsets.safeDrawing.asPaddingValues()
    Column(
        Modifier
            .fillMaxSize()
            .background(colors.background)
            .verticalScroll(rememberScrollState())
            .padding(
                start = insets.calculateLeftPadding(LayoutDirection.Ltr),
                end = insets.calculateRightPadding(LayoutDirection.Ltr),
                top = insets.calculateTopPadding(),
                bottom = 24.dp + insets.calculateBottomPadding(),
            ),
    ) {
        Row(
            Modifier.fillMaxWidth().hairlineBottom(colors.border).padding(horizontal = 4.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                Modifier
                    .size(48.dp)
                    .clickable(role = Role.Button) { onEvent(SettingsEvent.Back) }
                    .semantics { contentDescription = SettingsCopy.BACK },
                contentAlignment = Alignment.Center,
            ) {
                Icon(TroupeIcons.ArrowLeft, contentDescription = null, tint = colors.foreground, modifier = Modifier.size(20.dp))
            }
            Text(
                SettingsCopy.TITLE,
                style = TroupeTheme.typography.sheetTitle,
                color = colors.foreground,
                modifier = Modifier.semantics { heading() },
            )
        }
        Column(Modifier.fillMaxWidth().widthIn(max = 640.dp).padding(horizontal = 16.dp, vertical = 16.dp)) {
            Text(
                SettingsCopy.CONNECTIONS,
                style = TroupeTheme.typography.sheetRowSubtitle,
                color = colors.mutedForeground,
                modifier = Modifier.padding(bottom = 8.dp).semantics { heading() },
            )
            SwitchRow(
                title = SettingsCopy.ALLOW_CLEARTEXT,
                detail = SettingsCopy.ALLOW_CLEARTEXT_DETAIL,
                checked = state.allowCleartextDirect,
                onChange = { onEvent(SettingsEvent.AllowCleartextDirect(it)) },
            )
        }
    }
}

@Composable
private fun SwitchRow(title: String, detail: String, checked: Boolean, onChange: (Boolean) -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .clickable(role = Role.Switch) { onChange(!checked) }
            .semantics(mergeDescendants = true) {
                role = Role.Switch
                toggleableState = ToggleableState(checked)
                stateDescription = if (checked) "On" else "Off"
            }
            .padding(vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Text(title, style = TroupeTheme.typography.sheetRowTitle, color = colors.foreground)
            Text(detail, style = TroupeTheme.typography.sheetRowSubtitle, color = colors.mutedForeground)
        }
        SettingsSwitch(checked, Modifier.clearAndSetSemantics {})
    }
}

/** The sheet row switch (`Switch size="ios"`): a 51x31 track and a 23dp thumb travelling 22dp. */
@Composable
private fun SettingsSwitch(checked: Boolean, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val x by animateDpAsState(
        if (checked) 26.dp else 4.dp,
        tween(if (TroupeTheme.reducedMotion) 0 else TroupeDurations.FAST, easing = TroupeEasing.Out),
        label = "switch-thumb",
    )
    Box(modifier.size(51.dp, 31.dp).background(if (checked) colors.switchTrackOn else colors.switchTrackOff, TroupeRadii.Full)) {
        Box(
            Modifier
                .offset(x = x, y = 4.dp)
                .size(23.dp)
                .troupeShadow(
                    TroupeTheme.shadows.control,
                    TroupeRadii.Full,
                    fill = if (checked) colors.switchThumbOn else colors.switchThumbOff,
                ),
        )
    }
}
