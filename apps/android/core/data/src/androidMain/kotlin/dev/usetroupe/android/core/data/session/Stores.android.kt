package dev.usetroupe.android.core.data.session

import android.content.Context
import dev.usetroupe.android.core.data.crypto.AesGcmSecretCipher
import dev.usetroupe.android.core.data.crypto.AndroidKeystoreSecretKeys
import dev.usetroupe.android.core.data.push.DataStorePushSettings

/** The app's store: `files/datastore/connect_session.preferences_pb`, Keystore-sealed. */
fun ConnectSessionStore.Companion.create(context: Context): ConnectSessionStore =
    ConnectSessionStore(
        dataStore = TroupeDataStores.preferences(context, TroupeDataStores.CONNECT_SESSION),
        cipher = AesGcmSecretCipher(AndroidKeystoreSecretKeys()),
    )

suspend fun DataStoreAppearanceSettings.Companion.create(context: Context): DataStoreAppearanceSettings =
    load(TroupeDataStores.preferences(context, TroupeDataStores.SETTINGS))

/** [ConnectionSettings] in `files/datastore/settings.preferences_pb`. */
suspend fun DataStoreConnectionSettings.Companion.create(context: Context): DataStoreConnectionSettings =
    load(TroupeDataStores.preferences(context, TroupeDataStores.SETTINGS))

/** [DictationSettings] in `files/datastore/settings.preferences_pb`. */
suspend fun DataStoreDictationSettings.Companion.create(context: Context): DataStoreDictationSettings =
    load(TroupeDataStores.preferences(context, TroupeDataStores.SETTINGS))

/** [SignInAgents] in `files/datastore/settings.preferences_pb`. */
suspend fun SignInAgents.Companion.create(context: Context): SignInAgents =
    load(TroupeDataStores.preferences(context, TroupeDataStores.SETTINGS))

/** `PushSettings` in `files/datastore/push.preferences_pb`. */
suspend fun DataStorePushSettings.Companion.create(context: Context): DataStorePushSettings =
    load(TroupeDataStores.preferences(context, TroupeDataStores.PUSH))

/** [LaunchPicksStore] in `files/datastore/settings.preferences_pb`. */
suspend fun DataStoreLaunchPicksStore.Companion.create(context: Context): DataStoreLaunchPicksStore =
    load(TroupeDataStores.preferences(context, TroupeDataStores.SETTINGS))

/** [ModelUsesStore] in `files/datastore/settings.preferences_pb`. */
suspend fun DataStoreModelUsesStore.Companion.create(context: Context): DataStoreModelUsesStore =
    load(TroupeDataStores.preferences(context, TroupeDataStores.SETTINGS))
