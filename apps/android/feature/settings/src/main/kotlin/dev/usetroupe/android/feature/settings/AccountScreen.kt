package dev.usetroupe.android.feature.settings

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import dev.usetroupe.android.core.design.RowDivider
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.TroupePhoneModal
import dev.usetroupe.android.core.design.sheet.SheetRow

/** Settings, Account: who is signed in, and Sign out, which asks first. */
@Composable
fun AccountScreen(state: SettingsUiState, onEvent: (SettingsEvent) -> Unit) {
    var confirming by rememberSaveable { mutableStateOf(false) }
    Box(Modifier.fillMaxSize()) {
        SettingsPageFrame(SettingsCopy.ACCOUNT, onBack = { onEvent(SettingsEvent.Back) }) {
            SheetRow(
                state.accountName,
                subtitle = if (state.signedIn) SettingsCopy.SIGNED_IN else SettingsCopy.NOT_SIGNED_IN_DETAIL,
                leading = if (state.signedIn) ({ PersonMark(state.initials) }) else null,
            )
            if (state.canSignOut) {
                RowDivider()
                SheetRow(SettingsCopy.SIGN_OUT, danger = true, enabled = !state.signingOut, onClick = { confirming = true })
                RowNote(SettingsCopy.SIGN_OUT_NOTE)
            }
        }
        TroupePhoneModal(
            visible = confirming,
            onDismissRequest = { confirming = false },
            title = SettingsCopy.SIGN_OUT_CONFIRM_TITLE,
            message = SettingsCopy.SIGN_OUT_CONFIRM_MESSAGE,
            confirmLabel = SettingsCopy.SIGN_OUT,
            dismissLabel = SettingsCopy.CANCEL,
            destructive = true,
            onConfirm = {
                confirming = false
                onEvent(SettingsEvent.SignOut)
            },
        )
    }
}

/** Settings, About: the version, and the connection log for a bug report. */
@Composable
fun AboutScreen(state: SettingsUiState, onEvent: (SettingsEvent) -> Unit) =
    SettingsPageFrame(SettingsCopy.ABOUT, onBack = { onEvent(SettingsEvent.Back) }) {
        SheetRow(SettingsCopy.VERSION, value = state.version)
        if (state.build.isNotEmpty()) SheetRow(SettingsCopy.BUILD, value = state.build)
        SheetRow(
            SettingsCopy.COPY_CONNECTION_LOG,
            subtitle = SettingsCopy.COPY_CONNECTION_LOG_DETAIL,
            value = SettingsCopy.COPIED.takeIf { state.logCopied },
            onClick = { onEvent(SettingsEvent.CopyConnectionLog) },
        )
    }
