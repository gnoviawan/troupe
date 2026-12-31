package dev.usetroupe.android.notifications

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import dev.usetroupe.android.MainActivity
import dev.usetroupe.android.R

/** [NoticeBoard] in the notification shade. */
class AndroidNoticeBoard(private val context: Context) : NoticeBoard {
    private val manager = NotificationManagerCompat.from(context)

    override val allowed: Boolean get() = manager.areNotificationsEnabled()

    override fun show(notice: Notice, quiet: Boolean) {
        if (!allowed) return
        createChannels()
        try {
            manager.notify(tag(notice.key), ID, build(notice, quiet))
        } catch (_: SecurityException) {
            // The permission went away between the check and the call.
        }
    }

    override fun clear(key: NoticeKey) = manager.cancel(tag(key), ID)

    override fun standing(): List<NoticeKey> = manager.activeNotifications.mapNotNull { shown ->
        val extras = shown.notification.extras
        val hostId = extras.getString(EXTRA_HOST) ?: return@mapNotNull null
        NoticeKey(ChatPlace(hostId, extras.getString(EXTRA_CHAT)), extras.getString(EXTRA_WAITING))
    }

    /** The notification itself, apart from showing it. */
    fun build(notice: Notice, quiet: Boolean = false): Notification {
        val open = NoticeTap.open(context, notice.key.place)
        val builder = NotificationCompat.Builder(context, notice.channel.id)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(notice.title)
            .setContentText(notice.text)
            .setStyle(NotificationCompat.BigTextStyle().bigText(notice.text))
            .setSubText(notice.computer)
            .setContentIntent(open)
            .setAutoCancel(true)
            .setOnlyAlertOnce(quiet)
            // The phone's own setting decides: one that hides content shows the public version while locked.
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
            .setPublicVersion(hidden(notice))
            .setCategory(
                when (notice.channel) {
                    NoticeChannel.NeedsYou -> NotificationCompat.CATEGORY_MESSAGE
                    NoticeChannel.Problems -> NotificationCompat.CATEGORY_ERROR
                    NoticeChannel.Finished -> NotificationCompat.CATEGORY_STATUS
                },
            )
            .setPriority(if (notice.channel == NoticeChannel.NeedsYou) NotificationCompat.PRIORITY_HIGH else NotificationCompat.PRIORITY_DEFAULT)
        builder.extras.apply {
            putString(EXTRA_HOST, notice.key.place.hostId)
            putString(EXTRA_CHAT, notice.key.place.chatId)
            putString(EXTRA_WAITING, notice.key.waiting)
        }
        if (notice.channel == NoticeChannel.NeedsYou) builder.addAction(0, REVIEW, open)
        if (notice.canReject) {
            builder.addAction(
                NotificationCompat.Action.Builder(0, REJECT, NoticeRejectReceiver.pending(context, notice))
                    .setAuthenticationRequired(true)
                    .build(),
            )
        }
        return builder.build()
    }

    private fun hidden(notice: Notice): Notification = NotificationCompat.Builder(context, notice.channel.id)
        .setSmallIcon(R.drawable.ic_notification)
        .setContentTitle(context.getString(R.string.app_name))
        .setContentText(NoticeText.hidden(notice))
        .build()

    private fun createChannels() {
        val system = context.getSystemService(NotificationManager::class.java)
        NoticeChannel.entries.forEach { channel ->
            val importance = if (channel == NoticeChannel.NeedsYou) NotificationManager.IMPORTANCE_HIGH else NotificationManager.IMPORTANCE_DEFAULT
            system.createNotificationChannel(NotificationChannel(channel.id, channel.title, importance))
        }
    }

    companion object {
        /** From Android 12 on a button can wait for the phone's unlock. Before, it would work on a locked phone. */
        val canAskToUnlock: Boolean get() = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S

        private const val ID = 1
        private const val REVIEW = "Review"
        private const val REJECT = "Reject"
        private const val EXTRA_HOST = "dev.usetroupe.android.host"
        private const val EXTRA_CHAT = "dev.usetroupe.android.chat"
        private const val EXTRA_WAITING = "dev.usetroupe.android.waiting"

        private fun tag(key: NoticeKey): String = listOf(key.place.hostId, key.place.chatId.orEmpty(), key.waiting.orEmpty()).joinToString("/")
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
