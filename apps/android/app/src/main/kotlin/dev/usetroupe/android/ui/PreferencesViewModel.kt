package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.session.AppearanceMode
import dev.usetroupe.android.core.data.session.AppearanceSettings
import dev.usetroupe.android.feature.settings.AppSettingsEvent
import dev.usetroupe.android.feature.settings.AppSettingsUiState
import dev.usetroupe.android.feature.settings.ThemeChoice
import dev.usetroupe.android.hosts.HostsPort
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

enum class PreferencesNav {
    Back,

    /** Every computer is forgotten: the gate shows sign in. */
    SignedOut,
}

/** What the Preferences page shows that is not a setting of its own. */
data class AboutThisPhone(val deviceName: String, val version: String)

/**
 * The Preferences page: the theme, the Connect account and sign out, this phone's name, the app
 * version and the connection log. [connectionReport] is the same report the computer picker
 * copies.
 */
class PreferencesViewModel(
    private val hosts: HostsPort,
    private val appearance: AppearanceSettings,
    private val about: AboutThisPhone,
    private val connectionReport: () -> String,
) : ViewModel() {
    private val local = MutableStateFlow(Local())

    val state: StateFlow<AppSettingsUiState> = combine(appearance.mode, hosts.account, local) { mode, account, l ->
        AppSettingsUiState(
            theme = mode.choice,
            signedIn = account.signedIn,
            connectLogin = account.login.takeIf { account.signedIn },
            deviceName = about.deviceName,
            version = about.version,
            logCopied = l.logCopied,
            signingOut = l.signingOut,
        )
    }.stateIn(
        viewModelScope,
        SharingStarted.Eagerly,
        AppSettingsUiState(theme = appearance.mode.value.choice, deviceName = about.deviceName, version = about.version),
    )

    private val _nav = MutableSharedFlow<PreferencesNav>(extraBufferCapacity = 4, onBufferOverflow = BufferOverflow.DROP_OLDEST)
    val nav: SharedFlow<PreferencesNav> = _nav.asSharedFlow()

    private val _clipboard = MutableSharedFlow<String>(extraBufferCapacity = 1, onBufferOverflow = BufferOverflow.DROP_OLDEST)

    /** Text the screen puts on the clipboard. */
    val clipboard: SharedFlow<String> = _clipboard.asSharedFlow()

    fun onEvent(event: AppSettingsEvent) {
        when (event) {
            AppSettingsEvent.Back -> {
                local.update { it.copy(logCopied = false) }
                _nav.tryEmit(PreferencesNav.Back)
            }
            is AppSettingsEvent.SetTheme -> viewModelScope.launch {
                appearance.setMode(if (event.theme.dark) AppearanceMode.Dark else AppearanceMode.Light)
            }
            AppSettingsEvent.CopyConnectionLog -> {
                _clipboard.tryEmit(connectionReport())
                local.update { it.copy(logCopied = true) }
            }
            AppSettingsEvent.SignOut -> signOut()
        }
    }

    /** Signs out of Connect, then forgets every computer with its keys and cached chats. */
    private fun signOut() {
        if (local.value.signingOut) return
        local.update { it.copy(signingOut = true) }
        viewModelScope.launch {
            try {
                hosts.signOut()
                hosts.hosts.value.orEmpty().forEach { hosts.remove(it.hostId) }
            } finally {
                local.update { it.copy(signingOut = false) }
            }
            _nav.emit(PreferencesNav.SignedOut)
        }
    }

    private data class Local(val logCopied: Boolean = false, val signingOut: Boolean = false)

    private val AppearanceMode.choice: ThemeChoice
        get() = if (this == AppearanceMode.Light) ThemeChoice.TroupeLight else ThemeChoice.Troupe
}
