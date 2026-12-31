package dev.usetroupe.android.notifications

/**
 * How messages reach this phone while the app is closed. One registration for each computer, named
 * by its host id, because each computer signs with its own key. The endpoint and the messages come
 * back through [Notifications.onEndpoint] and [Notifications.onMessage].
 */
interface PushTransport {
    /** Something on this phone can receive for the app. */
    fun available(): Boolean

    /** Asks for an endpoint for [hostId]; asking again renews it. False when the phone cannot ask. */
    fun register(hostId: String, publicKey: String): Boolean

    fun unregister(hostId: String)
}
