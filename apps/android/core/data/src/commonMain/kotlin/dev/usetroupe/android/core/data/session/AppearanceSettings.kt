package dev.usetroupe.android.core.data.session

import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.stringPreferencesKey
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first

/**
 * Light or dark (`AppearanceMode`, `types/settings.ts:64`), or [System]: follow the phone's dark
 * theme setting. The web client has no system choice; the phone redesign does (mockup `b-settings`).
 */
enum class AppearanceMode(val wire: String) {
    System("system"),
    Dark("dark"),
    Light("light"),
    ;

    /** Whether to draw dark, given the phone's own dark theme setting. */
    fun isDark(systemDark: Boolean): Boolean = when (this) {
        System -> systemDark
        Dark -> true
        Light -> false
    }

    companion object {
        /** Dark is the default, as on the web client (`types/settings.ts:285`). */
        fun of(wire: String?): AppearanceMode = entries.firstOrNull { it.wire == wire } ?: Dark
    }
}

/** How the app looks on this device. Not secret, not synced. */
interface AppearanceSettings {
    val mode: StateFlow<AppearanceMode>

    suspend fun setMode(mode: AppearanceMode)
}

class InMemoryAppearanceSettings(mode: AppearanceMode = AppearanceMode.Dark) : AppearanceSettings {
    private val current = MutableStateFlow(mode)
    override val mode: StateFlow<AppearanceMode> = current.asStateFlow()

    override suspend fun setMode(mode: AppearanceMode) {
        current.value = mode
    }
}

/** [AppearanceSettings] in the settings preferences file. */
class DataStoreAppearanceSettings private constructor(
    private val dataStore: DataStore<Preferences>,
    initial: AppearanceMode,
) : AppearanceSettings {
    private val current = MutableStateFlow(initial)
    override val mode: StateFlow<AppearanceMode> = current.asStateFlow()

    override suspend fun setMode(mode: AppearanceMode) {
        dataStore.edit { it[KEY_APPEARANCE_MODE] = mode.wire }
        current.value = mode
    }

    companion object {
        private val KEY_APPEARANCE_MODE = stringPreferencesKey("appearance_mode")

        /** Reads the stored mode once, so the first frame already draws in it. */
        suspend fun load(dataStore: DataStore<Preferences>): DataStoreAppearanceSettings =
            DataStoreAppearanceSettings(dataStore, AppearanceMode.of(dataStore.data.first()[KEY_APPEARANCE_MODE]))
    }
}
