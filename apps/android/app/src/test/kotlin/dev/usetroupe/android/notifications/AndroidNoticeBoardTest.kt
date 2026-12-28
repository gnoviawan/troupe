package dev.usetroupe.android.notifications

import android.app.Notification
import android.app.NotificationManager
import android.content.Context
import android.content.Intent
import dev.usetroupe.android.MainActivity
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf

/** The notification as Android gets it: its words, its buttons, its channel, and where a tap leads. */
@RunWith(RobolectricTestRunner::class)
class AndroidNoticeBoardTest {
    private val context: Context = RuntimeEnvironment.getApplication()
    private val board = AndroidNoticeBoard(context)
    private val system = context.getSystemService(NotificationManager::class.java)

    private val place = ChatPlace("host-a", "c2")
    private val waiting = Notice(NoticeKey(place, "req-1"), NoticeChannel.NeedsYou, "Clean up the build cache", "Needs you. Wants your approval.", computer = "Studio")

    private fun Notification.text(key: String) = extras.getCharSequence(key)?.toString()

    @Test
    fun needsYouIsLoudAndTheOthersAreNot() {
        board.show(waiting)
        assertEquals(
            listOf("Needs you" to NotificationManager.IMPORTANCE_HIGH, "Failed or at a limit" to NotificationManager.IMPORTANCE_DEFAULT, "Finished" to NotificationManager.IMPORTANCE_DEFAULT),
            listOf("needs-you", "problems", "finished").map { system.getNotificationChannel(it) }.map { it.name.toString() to it.importance },
        )
        val shown = system.activeNotifications.single().notification
        assertEquals("needs-you", shown.channelId)
        assertEquals("Clean up the build cache", shown.text(Notification.EXTRA_TITLE))
        assertEquals("Needs you. Wants your approval.", shown.text(Notification.EXTRA_TEXT))
        assertEquals("Studio", shown.text(Notification.EXTRA_SUB_TEXT))
        assertEquals(listOf("Review"), shown.actions.map { it.title.toString() })
    }

    @Test
    fun rejectAsksForTheUnlockFirstAndAnswersItsOwnRequest() {
        board.show(waiting.copy(canReject = true))
        board.show(waiting.copy(key = NoticeKey(place, "req-2"), canReject = true))
        val rejects = system.activeNotifications.map { shown -> shown.notification.actions.single { it.title == "Reject" } }
        assertTrue(rejects.all { it.isAuthenticationRequired })
        assertEquals(setOf("req-1", "req-2"), rejects.map { shadowOf(it.actionIntent).savedIntent.getStringExtra("request") }.toSet())
    }

    @Test
    fun aRequestHasItsOwnNotificationAndAnEndReplacesTheEndBefore() {
        board.show(waiting)
        board.show(waiting.copy(text = "Needs you to allow: npm test"))
        board.show(waiting.copy(key = NoticeKey(place, "req-2")))
        board.show(waiting.copy(key = NoticeKey(place), channel = NoticeChannel.Finished, text = "Finished."))
        board.show(waiting.copy(key = NoticeKey(place), channel = NoticeChannel.Problems, text = "Stopped before the end."))
        assertEquals(setOf(NoticeKey(place, "req-1"), NoticeKey(place, "req-2"), NoticeKey(place)), board.standing().toSet())
        assertEquals(3, system.activeNotifications.size)

        board.clear(NoticeKey(place, "req-1"))
        assertEquals("a new process reads them from Android", setOf(NoticeKey(place, "req-2"), NoticeKey(place)), AndroidNoticeBoard(context).standing().toSet())
    }

    @Test
    fun aTapLeadsToItsOwnChat() {
        val first = NoticeTap.open(context, place)
        val second = NoticeTap.open(context, ChatPlace("host-b", "c2"))
        assertNotEquals(first, second)
        val intent = shadowOf(second).savedIntent
        assertEquals(MainActivity::class.java.name, intent.component?.className)
        assertEquals(ChatPlace("host-b", "c2"), NoticeTap.placeOf(intent))
    }

    @Test
    fun aTapKeepsAnyIdAndOtherIntentsAreNotTaps() {
        val odd = ChatPlace("host/ä?&=#", "chat 1&chat=2")
        assertEquals(odd, NoticeTap.placeOf(NoticeTap.intent(context, odd)))
        assertEquals(ChatPlace("host-a", null), NoticeTap.placeOf(NoticeTap.intent(context, ChatPlace("host-a", null))))
        assertNull(NoticeTap.placeOf(Intent(Intent.ACTION_MAIN)))
        assertNull(NoticeTap.placeOf(null))
    }

    @Test
    fun nothingIsShownWithoutThePermission() {
        shadowOf(system).setNotificationsEnabled(false)
        assertFalse(board.allowed)
        board.show(waiting)
        assertEquals(0, system.activeNotifications.size)
    }
}
