package dev.usetroupe.android.core.data.push

import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.MutablePreferences
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.stringPreferencesKey
import dev.usetroupe.android.core.model.PushKind
import dev.usetroupe.android.core.model.PushSubscription
import dev.usetroupe.android.core.model.TroupeJson
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable

/** What this phone tells the user about, for every computer. Everything is off until they turn it on. */
data class NotificationChoices(
    val needsYou: Boolean = false,
    val problems: Boolean = false,
    val finished: Boolean = false,
    /** The command itself may stand in a notification, also on a locked phone. */
    val showCommand: Boolean = false,
    /** Reject on a notification. */
    val rejectButton: Boolean = false,
) {
    val any: Boolean get() = needsYou || problems || finished

    /** What a computer has to send for this; it counts a failed turn apart (`push.subscribe`, `kinds`). */
    val kinds: List<PushKind>
        get() = buildList {
            if (needsYou) {
                add(PushKind.PermissionNeeded)
                add(PushKind.QuestionWaiting)
                add(PushKind.DevicePaired)
                add(PushKind.DeviceChangesRequested)
            }
            if (problems) add(PushKind.TurnFailed)
            if (finished) add(PushKind.TurnFinished)
        }
}

/** This phone's registration for one computer: where its messages go, and the host's id for it. */
@Serializable
data class ComputerRegistration(
    /** The computer's VAPID key the endpoint was made for. */
    val publicKey: String,
    val subscription: PushSubscription? = null,
    /** The host's id for [subscribed]. */
    val id: String? = null,
    /** The endpoint the host knows. */
    val subscribed: String? = null,
    /** What the host was asked to send; null is everything, as an app before this list asked for. */
    val kinds: List<PushKind>? = null,
) {
    private val knowsEndpoint: Boolean get() = id != null && subscription != null && subscription.endpoint == subscribed

    /** The host has been told exactly this. */
    fun tells(kinds: List<PushKind>): Boolean = knowsEndpoint && this.kinds == kinds

    /** Everything in [kinds] arrives, and maybe more. */
    fun covers(kinds: List<PushKind>): Boolean = knowsEndpoint && (this.kinds == null || this.kinds.containsAll(kinds))

    override fun toString(): String = "ComputerRegistration(id=$id, current=$knowsEndpoint)"
}

/** [NotificationChoices] and each computer's [ComputerRegistration], kept on this phone. */
interface PushSettings {
    val choices: StateFlow<NotificationChoices>

    suspend fun setChoices(choices: NotificationChoices)

    /** By host id. */
    val registrations: StateFlow<Map<String, ComputerRegistration>>

    /** Null forgets [hostId]. */
    suspend fun setRegistration(hostId: String, registration: ComputerRegistration?)
}

class InMemoryPushSettings(choices: NotificationChoices = NotificationChoices()) : PushSettings {
    private val _choices = MutableStateFlow(choices)
    override val choices: StateFlow<NotificationChoices> = _choices.asStateFlow()

    private val _registrations = MutableStateFlow(emptyMap<String, ComputerRegistration>())
    override val registrations: StateFlow<Map<String, ComputerRegistration>> = _registrations.asStateFlow()

    override suspend fun setChoices(choices: NotificationChoices) {
        _choices.value = choices
    }

    override suspend fun setRegistration(hostId: String, registration: ComputerRegistration?) {
        _registrations.value = _registrations.value.with(hostId, registration)
    }
}

/** [PushSettings] in one preferences file (`files/datastore/push.preferences_pb`). */
class DataStorePushSettings private constructor(
    private val dataStore: DataStore<Preferences>,
    prefs: Preferences,
) : PushSettings {
    private val _choices = MutableStateFlow(
        NotificationChoices(
            needsYou = prefs[NEEDS_YOU] ?: false,
            problems = prefs[PROBLEMS] ?: false,
            finished = prefs[FINISHED] ?: false,
            showCommand = prefs[SHOW_COMMAND] ?: false,
            rejectButton = prefs[REJECT_BUTTON] ?: false,
        ),
    )
    override val choices: StateFlow<NotificationChoices> = _choices.asStateFlow()

    private val _registrations = MutableStateFlow(
        prefs[REGISTRATIONS]?.let { json ->
            runCatching { TroupeJson.decodeFromString<Map<String, ComputerRegistration>>(json) }.getOrNull()
        }.orEmpty(),
    )
    override val registrations: StateFlow<Map<String, ComputerRegistration>> = _registrations.asStateFlow()

    override suspend fun setChoices(choices: NotificationChoices) {
        _choices.value = choices
        write {
            it[NEEDS_YOU] = choices.needsYou
            it[PROBLEMS] = choices.problems
            it[FINISHED] = choices.finished
            it[SHOW_COMMAND] = choices.showCommand
            it[REJECT_BUTTON] = choices.rejectButton
        }
    }

    override suspend fun setRegistration(hostId: String, registration: ComputerRegistration?) {
        _registrations.value = _registrations.value.with(hostId, registration)
        write { it[REGISTRATIONS] = TroupeJson.encodeToString(_registrations.value) }
    }

    private suspend fun write(change: (MutablePreferences) -> Unit) {
        withContext(NonCancellable) { dataStore.edit(change) }
    }

    companion object {
        private val NEEDS_YOU = booleanPreferencesKey("needs_you")
        private val PROBLEMS = booleanPreferencesKey("problems")
        private val FINISHED = booleanPreferencesKey("finished")
        private val SHOW_COMMAND = booleanPreferencesKey("show_command")
        private val REJECT_BUTTON = booleanPreferencesKey("reject_button")
        private val REGISTRATIONS = stringPreferencesKey("registrations")

        suspend fun load(dataStore: DataStore<Preferences>): DataStorePushSettings =
            DataStorePushSettings(dataStore, dataStore.data.first())
    }
}

private fun Map<String, ComputerRegistration>.with(hostId: String, registration: ComputerRegistration?): Map<String, ComputerRegistration> =
    if (registration == null) this - hostId else this + (hostId to registration)
