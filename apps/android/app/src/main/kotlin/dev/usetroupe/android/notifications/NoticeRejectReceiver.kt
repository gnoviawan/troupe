package dev.usetroupe.android.notifications

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.net.Uri

/** Reject on a notification. Android has asked for the unlock before this runs. */
class NoticeRejectReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val hostId = intent.getStringExtra(HOST) ?: return
        val chatId = intent.getStringExtra(CHAT) ?: return
        val requestId = intent.getStringExtra(REQUEST) ?: return
        val held = goAsync()
        notificationsOf(context).reject(NoticeKey(ChatPlace(hostId, chatId), requestId), intent.getStringExtra(TITLE).orEmpty()) { held.finish() }
    }

    companion object {
        private const val HOST = "host"
        private const val CHAT = "chat"
        private const val REQUEST = "request"
        private const val TITLE = "title"

        fun pending(context: Context, notice: Notice): PendingIntent {
            val (place, requestId) = notice.key
            val intent = Intent(context, NoticeRejectReceiver::class.java)
                // The data makes each request's pending intent its own; extras do not count for that.
                .setData(Uri.Builder().scheme("troupe").authority("reject").appendPath(place.hostId).appendPath(requestId.orEmpty()).build())
                .putExtra(HOST, place.hostId)
                .putExtra(CHAT, place.chatId)
                .putExtra(REQUEST, requestId)
                .putExtra(TITLE, notice.title)
            return PendingIntent.getBroadcast(context, 0, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
        }
    }
}
