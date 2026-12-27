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
    private val waiting = Notice(place, NoticeChannel.NeedsYou, "Clean up the build cache", "Needs you. Wants your approval.", computer = "Studio")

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
    fun theButtonsAskForTheUnlockFirst() {
        board.show(waiting.copy(requestId = "req-1", buttons = listOf(NoticeButton.AllowOnce, NoticeButton.Reject)))
        val actions = system.activeNotifications.single().notification.actions
        assertEquals(listOf("Allow once", "Reject"), actions.map { it.title.toString() })
        assertTrue(actions.all { it.isAuthenticationRequired })
        assertNotEquals("each button is its own intent", actions[0].actionIntent, actions[1].actionIntent)
    }

    @Test
    fun aNotificationThatStillChangesHasNoButton() {
        board.show(waiting.copy(unsettled = true))
        assertNull(system.activeNotifications.single().notification.actions)
    }

    @Test
    fun aChatHasOneNotificationAndEachChatItsOwn() {
        board.show(waiting)
        board.show(waiting.copy(text = "Needs you. Asks a question."))
        board.show(waiting.copy(place = ChatPlace("host-a", "c3"), channel = NoticeChannel.Finished))
        board.show(waiting.copy(place = ChatPlace("host-b", "c2")))
        assertEquals(3, system.activeNotifications.size)
        assertEquals(setOf(place, ChatPlace("host-b", "c2")), board.needsYou().toSet())

        board.clear(place)
        board.clearComputer("host-b")
        assertEquals(1, system.activeNotifications.size)
        assertEquals(emptyList<ChatPlace>(), board.needsYou())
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
