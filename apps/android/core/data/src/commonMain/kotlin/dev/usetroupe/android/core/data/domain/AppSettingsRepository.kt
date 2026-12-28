package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.simpleNameOf
import dev.usetroupe.android.core.model.StoreReadPayload
import dev.usetroupe.android.core.model.StoreWritePayload
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.model.WsWatchName
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.catch
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/** The store key of the app settings every device of a host shares (`sync.rs` `Shared::AppSettings`). */
const val APP_SETTINGS_STORE_KEY: String = "shared/lww/settings/app"

/** Draws an agent's `openui` code blocks as cards; absent is off (`chat_cards.rs` `SETTING`). */
private const val CARDS_SETTING = "openUiCards"

/**
 * The app settings this phone shares with the desktop and the web app, kept live by the `store`
 * watch. A change is written over a fresh read with its revision, so it touches its own field and
 * no other device's (`store/lww.rs`).
 */
class AppSettingsRepository(private val link: HostLink, scope: CoroutineScope) {
    private val _cards = MutableStateFlow(false)
    private val _loaded = MutableStateFlow(false)
    private val writes = Mutex()

    /** Whether cards in replies are on. */
    val cards: StateFlow<Boolean> = _cards.asStateFlow()

    /** The host has said what is stored; until then [cards] is only the default. */
    val loaded: StateFlow<Boolean> = _loaded.asStateFlow()

    init {
        scope.launch {
            link.watch(WsWatchName.Store, APP_SETTINGS_STORE_KEY)
                .catch { failure -> DataLog.warn("app settings watch ended: ${simpleNameOf(failure)}") }
                .collect { update ->
                    if (update is WatchUpdate.Store) {
                        _cards.value = update.state.value.setting(CARDS_SETTING)
                        _loaded.value = true
                    }
                }
        }
    }

    /** Turns cards on or off for every device. They follow at once, and go back when the host does not save it. */
    suspend fun setCards(on: Boolean): Boolean = writes.withLock {
        val before = _cards.value
        _cards.value = on
        val saved = write(CARDS_SETTING, on)
        _cards.value = saved?.setting(CARDS_SETTING) ?: before
        saved != null
    }

    /** The settings as stored after [name] is [on], or null when they were not saved. */
    private suspend fun write(name: String, on: Boolean): JsonElement? {
        val read = link.request(WsMethods.StoreRead, StoreReadPayload(APP_SETTINGS_STORE_KEY))
        val stored = read.okOrNull() ?: return null.also { DataLog.warn("store_read $APP_SETTINGS_STORE_KEY failed: ${read.failureLabel()}") }
        val envelope = stored.value as? JsonObject
        val value = JsonObject(
            mapOf("_version" to (envelope?.get("_version") ?: JsonPrimitive(1)), "data" to JsonObject(stored.value.data().orEmpty() + (name to JsonPrimitive(on)))),
        )
        val reply = link.request(WsMethods.StoreWrite, StoreWritePayload(APP_SETTINGS_STORE_KEY, value, stored.revision))
        val written = reply.okOrNull() ?: return null.also { DataLog.warn("store_write $APP_SETTINGS_STORE_KEY failed: ${reply.failureLabel()}") }
        return written.value ?: value
    }
}

/** What a stored value's `{_version, data}` holds. */
private fun JsonElement?.data(): JsonObject? = (this as? JsonObject)?.get("data") as? JsonObject

private fun JsonElement?.setting(name: String): Boolean = (data()?.get(name) as? JsonPrimitive)?.content == "true"
