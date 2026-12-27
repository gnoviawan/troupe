package dev.usetroupe.android.notifications

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.net.Uri
import dev.usetroupe.android.core.data.push.RequestAnswer

/** Allow once and Reject on a notification. Android has asked for the unlock before this runs. */
class NoticeAnswerReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val hostId = intent.getStringExtra(HOST) ?: return
        val chatId = intent.getStringExtra(CHAT) ?: return
        val requestId = intent.getStringExtra(REQUEST) ?: return
        val answer = RequestAnswer.entries.firstOrNull { it.name == intent.getStringExtra(ANSWER) } ?: return
        val held = goAsync()
        notificationsOf(context).answer(ChatPlace(hostId, chatId), requestId, answer, title = intent.getStringExtra(TITLE).orEmpty()) { held.finish() }
    }

    companion object {
        private const val HOST = "host"
        private const val CHAT = "chat"
        private const val REQUEST = "request"
        private const val ANSWER = "answer"
        private const val TITLE = "title"

        fun pending(context: Context, notice: Notice, chatId: String, requestId: String, button: NoticeButton): PendingIntent {
            val answer = when (button) {
                NoticeButton.AllowOnce -> RequestAnswer.AllowOnce
                NoticeButton.Reject -> RequestAnswer.Reject
            }
            val intent = Intent(context, NoticeAnswerReceiver::class.java)
                .setData(Uri.Builder().scheme("troupe").authority("answer").appendPath(notice.place.hostId).appendPath(requestId).appendPath(answer.name).build())
                .putExtra(HOST, notice.place.hostId)
                .putExtra(CHAT, chatId)
                .putExtra(REQUEST, requestId)
                .putExtra(ANSWER, answer.name)
                .putExtra(TITLE, notice.title)
            return PendingIntent.getBroadcast(context, 0, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
        }
    }
}
