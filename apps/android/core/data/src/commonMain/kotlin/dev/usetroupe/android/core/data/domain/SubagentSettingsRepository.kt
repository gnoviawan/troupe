package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.SubagentSettings
import dev.usetroupe.android.core.model.SubagentSettingsChange
import dev.usetroupe.android.core.model.SubagentSettingsMethods
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * What agents of the host may start themselves. No watch says when another device changed it, so a
 * page reads it each time it opens; every answer here is the host's new state.
 */
class SubagentSettingsRepository(private val link: HostLink) {
    private val _settings = MutableStateFlow<SubagentSettings?>(null)

    /** The last answer; null before the first one. */
    val settings: StateFlow<SubagentSettings?> = _settings.asStateFlow()

    suspend fun read(): SetupResult<SubagentSettings> =
        link.request(SubagentSettingsMethods.Get, Empty).toSetup("subagent_settings_get") { it }.also(::keep)

    suspend fun change(change: SubagentSettingsChange): SetupResult<SubagentSettings> =
        link.request(SubagentSettingsMethods.Set, change).toSetup("subagent_settings_set") { it }.also(::keep)

    private fun keep(result: SetupResult<SubagentSettings>) {
        if (result is SetupResult.Done) _settings.value = result.value
    }
}
