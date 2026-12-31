package dev.usetroupe.android.notifications

import android.app.NotificationManager
import android.content.Context
import android.os.Build
import android.os.Looper
import dev.usetroupe.android.core.data.crypto.HostKeyManager
import dev.usetroupe.android.core.data.crypto.SecretCipher
import dev.usetroupe.android.core.data.db.TroupeDb
import dev.usetroupe.android.core.data.db.inMemory
import dev.usetroupe.android.core.data.host.AccessLevel
import dev.usetroupe.android.core.data.host.HostRepository
import dev.usetroupe.android.core.data.push.InMemoryPushSettings
import dev.usetroupe.android.core.data.push.NotificationChoices
import dev.usetroupe.android.core.net.crypto.DeviceSigner
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.Fixtures.HOST_A
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.shadows.ShadowPowerManager
import org.robolectric.util.ReflectionHelpers

/** The notifications as the app builds them, over the real saved computers. */
@RunWith(RobolectricTestRunner::class)
class PhoneNotificationsTest {
    private val phone: Context = RuntimeEnvironment.getApplication()
    private val db = TroupeDb.inMemory(phone)
    private val saved = HostRepository(db, Plain, NoKeys)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    @After
    fun tearDown() {
        scope.cancel()
        db.close()
    }

    /** The buttons of a request's notification on a phone with [access] to the computer. */
    private fun buttonsWith(access: AccessLevel, android: Int = Build.VERSION_CODES.UPSIDE_DOWN_CAKE): List<String> {
        runBlocking {
            saved.saveHost(HOST_A, "Studio", "spki-a")
            saved.saveCredential(HOST_A, "secret", deviceId = null, access = access)
        }
        val push = phoneNotifications(
            saved = saved,
            board = AndroidNoticeBoard(phone),
            settings = InMemoryPushSettings(NotificationChoices(needsYou = true, rejectButton = true)),
            transport = FakeTransport(),
            // The request still waits: the app takes a notification away when the computer says that nothing does.
            reach = FakeReach(mapOf(HOST_A to PushWorld.computer("key-a", "sub-a").apply { needing = setOf("c2") })),
            hosts = FakeHostsPort(listOf(Fixtures.host(HOST_A, "Studio"))),
            sessions = FakeSessions(FakeWorkspace()),
            foreground = MutableStateFlow(false),
            scope = scope,
            canAskToUnlock = onAndroid(android) { AndroidNoticeBoard.canAskToUnlock },
            keepAwake = { KeepAwake(phone) },
        )
        push.onMessage(
            HOST_A,
            """{"v":1,"eventId":"e1","hostId":"$HOST_A","chatId":"c2","kind":"permission-needed","url":"/","title":"Add dark mode","body":"Approval needed: npm test"}""",
        )
        assertTrue("the phone may not sleep now", ShadowPowerManager.getLatestWakeLock().isHeld)
        val board = phone.getSystemService(NotificationManager::class.java)
        // The database answers on a thread of its own.
        for (turn in 1..200) {
            shadowOf(Looper.getMainLooper()).idle()
            if (board.activeNotifications.isNotEmpty() && !ShadowPowerManager.getLatestWakeLock().isHeld) break
            Thread.sleep(10)
        }
        assertFalse("it is done", ShadowPowerManager.getLatestWakeLock().isHeld)
        return board.activeNotifications.single().notification.actions.map { it.title.toString() }
    }

    @Test
    fun aPhoneThatMayOnlyLookGetsNoReject() = assertEquals(listOf("Review"), buttonsWith(AccessLevel.VIEW_ONLY))

    @Test
    fun aPhoneThatMayAnswerGetsReject() = assertEquals(listOf("Review", "Reject"), buttonsWith(AccessLevel.FULL_CONTROL))

    /** Before Android 12 a button works on a locked phone. */
    @Test
    fun aPhoneThatCannotAskForTheUnlockGetsNoReject() {
        assertEquals(listOf("Review"), buttonsWith(AccessLevel.FULL_CONTROL, android = Build.VERSION_CODES.R))
    }

    @Test
    fun fromAndroid12OnItCanAsk() = assertEquals(listOf("Review", "Reject"), buttonsWith(AccessLevel.FULL_CONTROL, android = Build.VERSION_CODES.S))

    private fun <T> onAndroid(version: Int, look: () -> T): T {
        val real = Build.VERSION.SDK_INT
        ReflectionHelpers.setStaticField(Build.VERSION::class.java, "SDK_INT", version)
        return try {
            look()
        } finally {
            ReflectionHelpers.setStaticField(Build.VERSION::class.java, "SDK_INT", real)
        }
    }

    private object Plain : SecretCipher {
        override fun seal(plaintext: ByteArray) = plaintext

        override fun open(sealed: ByteArray) = sealed
    }

    private object NoKeys : HostKeyManager {
        override fun signer(hostId: String): DeviceSigner = error("nothing is signed here")

        override fun delete(hostId: String) = Unit

        override fun contains(hostId: String) = false
    }
}
