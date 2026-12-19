package dev.usetroupe.android.core.data.session

import android.content.Context
import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.core.longPreferencesKey
import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.crypto.AesGcmSecretCipher
import dev.usetroupe.android.core.data.crypto.AndroidKeystoreSecretKeys
import dev.usetroupe.android.core.data.crypto.SecretCipher
import dev.usetroupe.android.core.net.connect.ConnectEntitlement
import dev.usetroupe.android.core.net.connect.ConnectUser
import dev.usetroupe.android.core.net.crypto.Base64Url
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.serialization.json.Json

/**
 * At-rest storage for the Connect session (spec §6.2: the `tcs_…` token, the Connect
 * origin, the issuer key and the account summary).
 *
 * The token never reaches the file unsealed: this store seals it with [cipher] (AES-256-GCM
 * under an Android Keystore key) and stores the base64url blob. The account summary is not
 * secret and is stored as JSON so a restored session can render before its first `/v1/me`.
 *
 * DataStore is used instead of SharedPreferences because it is transactional, exposes the
 * contents as a cold [Flow], and has no global mutable state.
 */
class ConnectSessionStore(
    private val dataStore: DataStore<Preferences>,
    private val cipher: SecretCipher = AesGcmSecretCipher(AndroidKeystoreSecretKeys()),
    private val clock: () -> Long = System::currentTimeMillis,
    private val json: Json = DefaultJson,
) {
    /** The stored session, or null before sign-in and after sign-out. */
    val session: Flow<StoredConnectSession?> = dataStore.data.map { decode(it) }

    suspend fun load(): StoredConnectSession? = decode(dataStore.data.first())

    /** Whether a session exists at all, without unsealing the token. */
    suspend fun hasSession(): Boolean = dataStore.data.first()[KEY_TOKEN] != null

    suspend fun save(session: StoredConnectSession) {
        val sealed = Base64Url.encode(cipher.seal(session.sessionToken.encodeToByteArray()))
        dataStore.edit { preferences ->
            preferences[KEY_CONNECT_URL] = session.connectUrl
            preferences[KEY_ISSUER_SPKI] = session.issuerPublicSpki
            preferences[KEY_TOKEN] = sealed
            preferences[KEY_USER] = json.encodeToString(ConnectUser.serializer(), session.user)
            preferences[KEY_ENTITLEMENT] =
                json.encodeToString(ConnectEntitlement.serializer(), session.entitlement)
            preferences[KEY_SAVED_AT] = session.savedAtMs
            preferences[KEY_EXPIRES_AT] = session.expiresAtMs
        }
    }

    /**
     * Signs out locally: drops every key this store owns. A token that is already gone is not
     * an error.
     */
    suspend fun clear() {
        dataStore.edit { preferences ->
            preferences.remove(KEY_CONNECT_URL)
            preferences.remove(KEY_ISSUER_SPKI)
            preferences.remove(KEY_TOKEN)
            preferences.remove(KEY_USER)
            preferences.remove(KEY_ENTITLEMENT)
            preferences.remove(KEY_SAVED_AT)
            preferences.remove(KEY_EXPIRES_AT)
        }
    }

    /** Whether the stored session is past its 30-day lifetime as of [nowMs]. */
    suspend fun isExpired(nowMs: Long = clock()): Boolean =
        load()?.isExpiredAt(nowMs) ?: false

    /**
     * Reads the stored session. A row that lost a key, or whose token no longer unseals (the
     * Keystore key was rotated away by a restore, for instance), reads as absent: the user
     * signs in again rather than the app showing a broken session.
     */
    private fun decode(preferences: Preferences): StoredConnectSession? {
        val connectUrl = preferences[KEY_CONNECT_URL] ?: return null
        val sealedToken = preferences[KEY_TOKEN] ?: return null
        val issuerSpki = preferences[KEY_ISSUER_SPKI] ?: return null
        val userJson = preferences[KEY_USER] ?: return null
        val entitlementJson = preferences[KEY_ENTITLEMENT] ?: return null
        val savedAt = preferences[KEY_SAVED_AT] ?: return null
        val expiresAt = preferences[KEY_EXPIRES_AT] ?: return null
        val token =
            try {
                val blob = Base64Url.decodeOrNull(sealedToken) ?: return null
                cipher.open(blob).decodeToString()
            } catch (e: Exception) {
                DataLog.warn("stored Connect session could not be unsealed; treating it as absent", e)
                return null
            }
        val user =
            try {
                json.decodeFromString(ConnectUser.serializer(), userJson)
            } catch (e: Exception) {
                DataLog.warn("stored Connect user summary is unreadable", e)
                return null
            }
        val entitlement =
            try {
                json.decodeFromString(ConnectEntitlement.serializer(), entitlementJson)
            } catch (e: Exception) {
                DataLog.warn("stored Connect entitlement is unreadable", e)
                return null
            }
        return StoredConnectSession(
            connectUrl = connectUrl,
            sessionToken = token,
            issuerPublicSpki = issuerSpki,
            user = user,
            entitlement = entitlement,
            savedAtMs = savedAt,
            expiresAtMs = expiresAt,
        )
    }

    companion object {
        private val KEY_CONNECT_URL = stringPreferencesKey("connect_url")
        private val KEY_ISSUER_SPKI = stringPreferencesKey("issuer_public_spki")
        private val KEY_TOKEN = stringPreferencesKey("session_token")
        private val KEY_USER = stringPreferencesKey("user_json")
        private val KEY_ENTITLEMENT = stringPreferencesKey("entitlement_json")
        private val KEY_SAVED_AT = longPreferencesKey("saved_at_ms")
        private val KEY_EXPIRES_AT = longPreferencesKey("expires_at_ms")

        private val DefaultJson = Json { ignoreUnknownKeys = true; explicitNulls = false }

        /** The app's store: `files/datastore/connect_session.preferences_pb`, Keystore-sealed. */
        fun create(context: Context): ConnectSessionStore =
            ConnectSessionStore(
                dataStore = TroupeDataStores.preferences(context, TroupeDataStores.CONNECT_SESSION),
            )
    }
}
