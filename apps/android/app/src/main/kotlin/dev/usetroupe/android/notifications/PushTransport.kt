package dev.usetroupe.android.notifications

import android.content.Context
import org.unifiedpush.android.connector.UnifiedPush

/**
 * How messages reach this phone while the app is closed. One registration for each computer, named
 * by its host id, because each computer signs with its own key. The endpoint and the messages come
 * back through [TroupePushService].
 */
interface PushTransport {
    /** Something on this phone can receive for the app. */
    fun available(): Boolean

    /** Asks for an endpoint for [hostId]; asking again renews it. False when the phone cannot ask. */
    fun register(hostId: String, publicKey: String): Boolean

    fun unregister(hostId: String)
}

/**
 * [PushTransport] over UnifiedPush. Google Play services deliver through the distributor built into
 * the app; a phone without them can use another push app that is installed.
 */
class UnifiedPushTransport(private val context: Context) : PushTransport {
    override fun available(): Boolean = distributor() != null

    override fun register(hostId: String, publicKey: String): Boolean {
        val distributor = distributor() ?: return false
        return try {
            // The last unregister forgets the saved one, and an uninstalled push app is gone.
            if (UnifiedPush.getSavedDistributor(context) != distributor) UnifiedPush.saveDistributor(context, distributor)
            UnifiedPush.register(context, instance = hostId, vapid = publicKey)
            true
        } catch (_: UnifiedPush.VapidNotValidException) {
            false
        }
    }

    override fun unregister(hostId: String) = UnifiedPush.unregister(context, hostId)

    private fun distributor(): String? {
        val installed = UnifiedPush.getDistributors(context)
        return context.packageName.takeIf { it in installed } ?: installed.firstOrNull()
    }
}
