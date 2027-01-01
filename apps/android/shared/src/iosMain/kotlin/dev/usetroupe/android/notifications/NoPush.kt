package dev.usetroupe.android.notifications

/** The computers send web push, which reaches no iPhone app. */
internal object NoPush : PushTransport {
    override fun available() = false

    override fun register(hostId: String, publicKey: String) = false

    override fun unregister(hostId: String) = Unit
}

/** Nothing to show without [NoPush] bringing it. */
internal object NoNotices : NoticeBoard {
    override val allowed = false

    override fun show(notice: Notice, quiet: Boolean) = Unit

    override fun clear(key: NoticeKey) = Unit

    override fun standing(): List<NoticeKey> = emptyList()
}
