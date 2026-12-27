package dev.usetroupe.android.notifications

import android.content.Context
import dev.usetroupe.android.TroupeApplication
import dev.usetroupe.android.core.model.PushKeys
import dev.usetroupe.android.core.model.PushSubscription
import org.unifiedpush.android.connector.FailedReason
import org.unifiedpush.android.connector.PushService
import org.unifiedpush.android.connector.data.PushEndpoint
import org.unifiedpush.android.connector.data.PushMessage

/** Where the push library hands over endpoints and messages, also when the app was closed. */
class TroupePushService : PushService() {
    private val notifications: Notifications get() = notificationsOf(this)

    override fun onNewEndpoint(endpoint: PushEndpoint, instance: String) {
        val keys = endpoint.pubKeySet ?: return notifications.onRegistrationFailed(instance)
        notifications.onEndpoint(instance, PushSubscription(endpoint.url, PushKeys(p256dh = keys.pubKey, auth = keys.auth)))
    }

    override fun onMessage(message: PushMessage, instance: String) {
        // The library opens the message (RFC 8291). One it cannot open was not made for this phone.
        if (message.decrypted) notifications.onMessage(instance, message.content.decodeToString())
    }

    override fun onRegistrationFailed(reason: FailedReason, instance: String) = notifications.onRegistrationFailed(instance)

    override fun onUnregistered(instance: String) = notifications.onUnregistered(instance)
}

internal fun notificationsOf(context: Context): Notifications =
    (context.applicationContext as TroupeApplication).container.notifications
