package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.session.ConnectionSettings
import dev.usetroupe.android.feature.settings.SettingsEvent
import dev.usetroupe.android.feature.settings.SettingsUiState
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch

enum class SettingsNav { Back }

/** The settings screen over [ConnectionSettings]. */
class SettingsViewModel(private val settings: ConnectionSettings) : ViewModel() {
    val state: StateFlow<SettingsUiState> = settings.allowCleartextDirect
        .map { SettingsUiState(allowCleartextDirect = it) }
        .stateIn(viewModelScope, SharingStarted.Eagerly, SettingsUiState(settings.allowCleartextDirect.value))

    private val _nav = MutableSharedFlow<SettingsNav>(extraBufferCapacity = 4, onBufferOverflow = BufferOverflow.DROP_OLDEST)
    val nav: SharedFlow<SettingsNav> = _nav.asSharedFlow()

    fun onEvent(event: SettingsEvent) {
        when (event) {
            SettingsEvent.Back -> _nav.tryEmit(SettingsNav.Back)
            is SettingsEvent.AllowCleartextDirect -> viewModelScope.launch { settings.setAllowCleartextDirect(event.allowed) }
        }
    }
}
