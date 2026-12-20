package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.net.crypto.P256KeyPair

/**
 * Another of the host's sockets ([channel], e.g. `/terminal/ws`) for the device a
 * [HostConnection] signed in: the same transport, host pin and [signIn]. It follows that
 * connection's route instead of racing its own, so there is one route plan and one auth path
 * per host.
 */
class SiblingChannel(
    val pin: HostPin,
    val channel: SocketChannel,
    val signIn: DeviceSignIn,
    private val sockets: SocketFactory,
    private val relayEphemeral: () -> P256KeyPair? = { null },
) {
    /** [route] resolved for [channel], or why it cannot be used. */
    fun target(route: HostRoute): RouteTarget = RouteTargets.resolve(route, channel)

    /** Opens [target]; on a relay [listener] hears `onOpen` once the E2EE channel is verified. */
    fun open(target: RouteTarget.Socket, listener: SocketListener): FrameSocket =
        openRouteSocket(sockets, target, pin, listener, relayEphemeral)
}
