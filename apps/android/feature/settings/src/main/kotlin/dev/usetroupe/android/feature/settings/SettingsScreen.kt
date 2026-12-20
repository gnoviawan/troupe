package dev.usetroupe.android.feature.settings

import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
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
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeColors
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupePhoneModal
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineBottom
import dev.usetroupe.android.core.design.sheet.SheetGroup
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.core.design.troupeShadow

/** The themes this app draws: the Troupe family of the web theme picker (`bundled-themes.ts`). */
enum class ThemeChoice(val label: String, val dark: Boolean) {
    Troupe("Troupe", dark = true),
    TroupeLight("Troupe Light", dark = false),
}

@Immutable
data class SettingsUiState(
    /** "Allow plain LAN connections", stored in core:data's `ConnectionSettings`. */
    val allowCleartextDirect: Boolean = false,
    val theme: ThemeChoice = ThemeChoice.Troupe,
    /** Signed in to Troupe Connect; otherwise this phone only pairs. */
    val signedIn: Boolean = false,
    /** The GitHub login Connect reported, when signed in. */
    val connectLogin: String? = null,
    /** The name this phone gives a computer when it pairs (connect-relay §1.3). */
    val deviceName: String = "",
    val version: String = "",
    val logCopied: Boolean = false,
    val signingOut: Boolean = false,
)

sealed interface SettingsEvent {
    data object Back : SettingsEvent

    data class AllowCleartextDirect(val allowed: Boolean) : SettingsEvent

    data class SetTheme(val theme: ThemeChoice) : SettingsEvent

    data object CopyConnectionLog : SettingsEvent

    /** Confirmed in the dialog. */
    data object SignOut : SettingsEvent
}

/**
 * Copy. Group and row wording follows the web Preferences window (`pages/AppPreferences.tsx`,
 * `pages/app-preferences/`, `remote-access-copy.ts`); rows the web client has no twin for are
 * written in the same voice.
 */
object SettingsCopy {
    /** The way in: the drawer footer button and the sign-in screen's link. */
    const val ENTRY = "Settings"
    const val TITLE = "Preferences"
    const val BACK = "Back"

    const val APPEARANCE = "Appearance"
    const val APPEARANCE_DETAIL = "Theme for this phone."
    const val THEME = "Theme"
    const val CHANGE_THEME = "Change theme"
    const val THEME_PICKER_TITLE = "Color themes"
    const val THEME_PICKER_HINT = "Tap a theme to apply it"
    const val CURRENTLY_APPLIED = "Currently applied"

    const val ACCOUNT = "Account"
    const val ACCOUNT_DETAIL = "Troupe Connect uses your GitHub account to find your computers. Nothing else is shared."
    const val LOGIN = "@{login}"
    const val SIGNED_IN = "Signed in with GitHub"
    const val NOT_SIGNED_IN = "Not signed in"
    const val NOT_SIGNED_IN_DETAIL = "This phone reaches your computers by pairing."
    const val SIGN_OUT = "Sign out"
    const val SIGN_OUT_CONFIRM_TITLE = "Sign out of Troupe?"
    const val SIGN_OUT_CONFIRM_MESSAGE =
        "This phone forgets your computers, its keys for them and the chats it saved. Your chats stay on your computers. Sign in or pair again to reconnect."
    const val CANCEL = "Cancel"

    const val THIS_PHONE = "This phone"
    const val NAME = "Name"
    const val NAME_DETAIL = "Shown on a computer when this phone pairs with it."

    const val CONNECTIONS = "Connections"
    const val ALLOW_CLEARTEXT = "Allow plain LAN connections"
    const val ALLOW_CLEARTEXT_DETAIL =
        "Connect to computers at http:// addresses on your own network. These connections are not encrypted."

    const val VERSION = "Version"
    const val VERSION_DETAIL = "Current app build."
    const val VERSION_ROW = "Troupe for Android {version}"
    const val LOGS = "Logs and bug reports"
    const val LOGS_DETAIL = "Diagnostics for troubleshooting issues."
    const val CONNECTION_LOG = "Connection log"
    const val CONNECTION_LOG_DETAIL = "How this phone reached the computer it shows, for a bug report. Secrets are left out."
    const val COPY = "Copy"
    const val COPIED = "Copied"
    const val COPY_CONNECTION_LOG = "Copy connection log"

    fun fill(template: String, key: String, value: String): String = template.replace("{$key}", value)
}

/**
 * The app's Preferences on a phone: the web Preferences window's groups that this app has, in the
 * web order (Appearance, then Remote access's Account and This computer, then About), as one
 * scrolling page under a back bar. Connections has no web counterpart; it sits right after
 * Appearance, so its switch is on screen without scrolling when opened from sign-in.
 */
@Composable
fun SettingsScreen(state: SettingsUiState, onEvent: (SettingsEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val insets = WindowInsets.safeDrawing.asPaddingValues()
    var pickingTheme by rememberSaveable { mutableStateOf(false) }
    var confirmingSignOut by rememberSaveable { mutableStateOf(false) }
    Box(Modifier.fillMaxSize().background(colors.background)) {
        Column(
            Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(
                    start = insets.calculateLeftPadding(LayoutDirection.Ltr),
                    end = insets.calculateRightPadding(LayoutDirection.Ltr),
                    top = insets.calculateTopPadding(),
                    bottom = 24.dp + insets.calculateBottomPadding(),
                ),
        ) {
            TopBar(onBack = { onEvent(SettingsEvent.Back) })
            Column(
                Modifier.fillMaxWidth().widthIn(max = 640.dp).padding(horizontal = 16.dp, vertical = 16.dp),
                verticalArrangement = Arrangement.spacedBy(24.dp),
            ) {
                SettingsGroup(SettingsCopy.APPEARANCE, SettingsCopy.APPEARANCE_DETAIL) {
                    SettingsRow(SettingsCopy.THEME, state.theme.label) {
                        TroupeButton(
                            text = SettingsCopy.CHANGE_THEME,
                            onClick = { pickingTheme = true },
                            variant = TroupeButtonVariant.Secondary,
                            size = TroupeButtonSize.Sm,
                        )
                    }
                }
                SettingsGroup(SettingsCopy.CONNECTIONS) {
                    SwitchRow(
                        title = SettingsCopy.ALLOW_CLEARTEXT,
                        detail = SettingsCopy.ALLOW_CLEARTEXT_DETAIL,
                        checked = state.allowCleartextDirect,
                        onChange = { onEvent(SettingsEvent.AllowCleartextDirect(it)) },
                    )
                }
                SettingsGroup(SettingsCopy.ACCOUNT, SettingsCopy.ACCOUNT_DETAIL) {
                    val login = state.connectLogin
                    SettingsRow(
                        title = when {
                            !state.signedIn -> SettingsCopy.NOT_SIGNED_IN
                            login != null -> SettingsCopy.fill(SettingsCopy.LOGIN, "login", login)
                            else -> SettingsCopy.SIGNED_IN
                        },
                        detail = if (state.signedIn) null else SettingsCopy.NOT_SIGNED_IN_DETAIL,
                    ) {
                        TroupeButton(
                            text = SettingsCopy.SIGN_OUT,
                            onClick = { confirmingSignOut = true },
                            variant = TroupeButtonVariant.Secondary,
                            size = TroupeButtonSize.Sm,
                            enabled = !state.signingOut,
                        )
                    }
                }
                SettingsGroup(SettingsCopy.THIS_PHONE) {
                    SettingsRow(SettingsCopy.NAME, SettingsCopy.NAME_DETAIL) {
                        Text(
                            text = state.deviceName,
                            style = TroupeTheme.typography.sheetRowTitle,
                            color = colors.mutedForeground,
                            maxLines = 1,
                            modifier = Modifier.widthIn(max = 160.dp),
                        )
                    }
                }
                SettingsGroup(SettingsCopy.VERSION, SettingsCopy.VERSION_DETAIL) {
                    SettingsRow(SettingsCopy.fill(SettingsCopy.VERSION_ROW, "version", state.version))
                }
                SettingsGroup(SettingsCopy.LOGS, SettingsCopy.LOGS_DETAIL) {
                    SettingsRow(SettingsCopy.CONNECTION_LOG, SettingsCopy.CONNECTION_LOG_DETAIL) {
                        TroupeButton(
                            text = if (state.logCopied) SettingsCopy.COPIED else SettingsCopy.COPY,
                            onClick = { onEvent(SettingsEvent.CopyConnectionLog) },
                            variant = TroupeButtonVariant.Secondary,
                            size = TroupeButtonSize.Sm,
                            leadingIcon = if (state.logCopied) TroupeIcons.Check else TroupeIcons.Copy,
                            modifier = Modifier.semantics { contentDescription = SettingsCopy.COPY_CONNECTION_LOG },
                        )
                    }
                }
            }
        }

        ThemePicker(
            visible = pickingTheme,
            applied = state.theme,
            onPick = { onEvent(SettingsEvent.SetTheme(it)) },
            onDismiss = { pickingTheme = false },
        )
        TroupePhoneModal(
            visible = confirmingSignOut,
            onDismissRequest = { confirmingSignOut = false },
            title = SettingsCopy.SIGN_OUT_CONFIRM_TITLE,
            message = SettingsCopy.SIGN_OUT_CONFIRM_MESSAGE,
            confirmLabel = SettingsCopy.SIGN_OUT,
            dismissLabel = SettingsCopy.CANCEL,
            destructive = true,
            onConfirm = {
                confirmingSignOut = false
                onEvent(SettingsEvent.SignOut)
            },
        )
    }
}

/** A 48dp back target and the window title; Android back does the same as the web close button. */
@Composable
private fun TopBar(onBack: () -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier.fillMaxWidth().hairlineBottom(colors.border).padding(horizontal = 4.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            Modifier
                .size(48.dp)
                .clickable(role = Role.Button, onClick = onBack)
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
}

/**
 * `SettingsGroup` (`components/settings/SettingsGroup.tsx`) stacked as on a phone: a medium heading
 * with muted helper text, then a `SettingsCard` (`rounded-lg bg-card shadow-control`) whose rows
 * are split by hairlines.
 */
@Composable
fun SettingsGroup(
    title: String,
    description: String? = null,
    content: @Composable ColumnScope.() -> Unit,
) {
    val colors = TroupeTheme.colors
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(
                title,
                style = TroupeTheme.typography.row.copy(fontWeight = FontWeight.Medium),
                color = colors.foreground,
                modifier = Modifier.semantics { heading() },
            )
            if (description != null) {
                Text(description, style = TroupeTheme.typography.caption, color = colors.mutedForeground)
            }
        }
        Column(
            Modifier
                .fillMaxWidth()
                .troupeShadow(TroupeTheme.shadows.control, TroupeRadii.LgShape, fill = colors.card)
                .clip(TroupeRadii.LgShape),
            content = content,
        )
    }
}

/** `SettingsRow` inline: label and description on the left, the control on the right, 16/12 padding. */
@Composable
fun SettingsRow(
    title: String,
    detail: String? = null,
    control: (@Composable () -> Unit)? = null,
) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Text(title, style = TroupeTheme.typography.sheetRowTitle.copy(fontWeight = FontWeight.Medium), color = colors.foreground)
            if (detail != null) {
                Text(
                    detail,
                    style = TroupeTheme.typography.sheetRowSubtitle,
                    color = colors.mutedForeground,
                    modifier = Modifier.padding(top = 2.dp),
                )
            }
        }
        control?.invoke()
    }
}

/** A [SettingsRow] whose whole row toggles the switch; screen readers hear one switch. */
@Composable
private fun SwitchRow(title: String, detail: String, checked: Boolean, onChange: (Boolean) -> Unit) {
    Box(
        Modifier
            .clickable(role = Role.Switch) { onChange(!checked) }
            .semantics(mergeDescendants = true) {
                role = Role.Switch
                toggleableState = ToggleableState(checked)
                stateDescription = if (checked) "On" else "Off"
            },
    ) {
        SettingsRow(title, detail) { SettingsSwitch(checked, Modifier.clearAndSetSemantics {}) }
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

/**
 * The theme picker (`components/ThemePicker.tsx`) as a phone sheet: the hint, then the Troupe
 * family's two rows, each with its four swatches. With one family there is no family heading.
 * Tapping a row applies it and keeps the sheet open, as on the web.
 */
@Composable
private fun ThemePicker(
    visible: Boolean,
    applied: ThemeChoice,
    onPick: (ThemeChoice) -> Unit,
    onDismiss: () -> Unit,
) {
    TroupeMobileSheet(visible = visible, onDismissRequest = onDismiss, title = SettingsCopy.THEME_PICKER_TITLE) {
        Text(
            SettingsCopy.THEME_PICKER_HINT,
            style = TroupeTheme.typography.caption,
            color = TroupeTheme.colors.mutedForeground,
            modifier = Modifier.padding(horizontal = 4.dp),
        )
        SheetGroup {
            ThemeChoice.entries.forEach { choice ->
                SheetRow(
                    title = choice.label,
                    leading = { Swatches(if (choice.dark) TroupeColors.Dark else TroupeColors.Light) },
                    value = if (choice == applied) SettingsCopy.CURRENTLY_APPLIED else null,
                    selected = choice == applied,
                    onClick = { onPick(choice) },
                )
            }
        }
    }
}

/** Four 7dp dots in a 2x2 grid: background, card, primary and foreground. */
@Composable
private fun Swatches(palette: TroupeColors) {
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        listOf(listOf(palette.background, palette.card), listOf(palette.primaryFill, palette.foreground)).forEach { pair ->
            Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                pair.forEach { color ->
                    Box(Modifier.size(7.dp).troupeShadow(TroupeTheme.shadows.control, CircleShape, fill = color))
                }
            }
        }
    }
}
