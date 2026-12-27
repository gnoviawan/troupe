package dev.usetroupe.android.notifications

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import dev.usetroupe.android.MainActivity
import dev.usetroupe.android.R

/** Notifications on the phone; a seam so tests see what would be shown. */
interface NoticeBoard {
    /** Android lets this app show notifications. */
    val allowed: Boolean

    /** [quiet] replaces the text of a standing one without a new sound. */
    fun show(notice: Notice, quiet: Boolean = false)

    fun clear(place: ChatPlace)

    fun clearComputer(hostId: String)

    /** The chats whose standing notification says they need the person. */
    fun needsYou(): List<ChatPlace>
}

class AndroidNoticeBoard(private val context: Context) : NoticeBoard {
    private val manager = NotificationManagerCompat.from(context)

    override val allowed: Boolean get() = manager.areNotificationsEnabled()

    override fun show(notice: Notice, quiet: Boolean) {
        if (!allowed) return
        createChannels()
        try {
            manager.notify(tag(notice.place), ID, build(notice, quiet))
        } catch (_: SecurityException) {
            // The permission went away between the check and the call.
        }
    }

    override fun clear(place: ChatPlace) = manager.cancel(tag(place), ID)

    override fun clearComputer(hostId: String) = standing().filter { it.first.hostId == hostId }.forEach { clear(it.first) }

    override fun needsYou(): List<ChatPlace> = standing().filter { it.second == NoticeChannel.NeedsYou.id }.map { it.first }

    private fun standing(): List<Pair<ChatPlace, String?>> = manager.activeNotifications.mapNotNull { shown ->
        val extras = shown.notification.extras
        val hostId = extras.getString(EXTRA_HOST) ?: return@mapNotNull null
        ChatPlace(hostId, extras.getString(EXTRA_CHAT)) to extras.getString(EXTRA_CHANNEL)
    }

    /** The notification itself, apart from showing it. */
    fun build(notice: Notice, quiet: Boolean = false): Notification {
        val open = NoticeTap.open(context, notice.place)
        val builder = NotificationCompat.Builder(context, notice.channel.id)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(notice.title)
            .setContentText(notice.text)
            .setStyle(NotificationCompat.BigTextStyle().bigText(notice.text))
            .setSubText(notice.computer)
            .setContentIntent(open)
            .setAutoCancel(true)
            .setOnlyAlertOnce(quiet)
            // The text already leaves out what the person did not want on a locked phone.
            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
            .setCategory(
                when (notice.channel) {
                    NoticeChannel.NeedsYou -> NotificationCompat.CATEGORY_MESSAGE
                    NoticeChannel.Problems -> NotificationCompat.CATEGORY_ERROR
                    NoticeChannel.Finished -> NotificationCompat.CATEGORY_STATUS
                },
            )
            .setPriority(if (notice.channel == NoticeChannel.NeedsYou) NotificationCompat.PRIORITY_HIGH else NotificationCompat.PRIORITY_DEFAULT)
        builder.extras.apply {
            putString(EXTRA_HOST, notice.place.hostId)
            putString(EXTRA_CHAT, notice.place.chatId)
            putString(EXTRA_CHANNEL, notice.channel.id)
        }
        val requestId = notice.requestId
        val chatId = notice.place.chatId
        if (requestId != null && chatId != null) {
            notice.buttons.forEach { button ->
                builder.addAction(
                    NotificationCompat.Action.Builder(0, button.label, NoticeAnswerReceiver.pending(context, notice, chatId, requestId, button))
                        .setAuthenticationRequired(true)
                        .build(),
                )
            }
        }
        if (notice.channel == NoticeChannel.NeedsYou && notice.buttons.isEmpty() && !notice.unsettled) builder.addAction(0, REVIEW, open)
        return builder.build()
    }

    private fun createChannels() {
        val system = context.getSystemService(NotificationManager::class.java)
        NoticeChannel.entries.forEach { channel ->
            val importance = if (channel == NoticeChannel.NeedsYou) NotificationManager.IMPORTANCE_HIGH else NotificationManager.IMPORTANCE_DEFAULT
            system.createNotificationChannel(NotificationChannel(channel.id, channel.title, importance))
        }
    }

    private companion object {
        const val ID = 1
        const val REVIEW = "Review"
        const val EXTRA_HOST = "dev.usetroupe.android.host"
        const val EXTRA_CHAT = "dev.usetroupe.android.chat"
        const val EXTRA_CHANNEL = "dev.usetroupe.android.channel"

        fun tag(place: ChatPlace): String = "${place.hostId}/${place.chatId.orEmpty()}"
    }
}

/** The intent behind a tapped notification, and how the activity reads it back. */
object NoticeTap {
    private const val ACTION = "dev.usetroupe.android.OPEN_CHAT"
    private const val HOST = "host"
    private const val CHAT = "chat"

    fun intent(context: Context, place: ChatPlace): Intent = Intent(context, MainActivity::class.java)
        .setAction(ACTION)
        // The data makes each chat's pending intent its own; extras do not count for that.
        .setData(
            Uri.Builder().scheme("troupe").authority("chat")
                .appendQueryParameter(HOST, place.hostId)
                .apply { place.chatId?.let { appendQueryParameter(CHAT, it) } }
                .build(),
        )
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)

    fun open(context: Context, place: ChatPlace): PendingIntent =
        PendingIntent.getActivity(context, 0, intent(context, place), PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)

    fun placeOf(intent: Intent?): ChatPlace? {
        if (intent?.action != ACTION) return null
        val data = intent.data?.takeIf { it.isHierarchical } ?: return null
        val hostId = data.getQueryParameter(HOST)?.takeIf { it.isNotEmpty() } ?: return null
        return ChatPlace(hostId, data.getQueryParameter(CHAT)?.takeIf { it.isNotEmpty() })
    }
}
