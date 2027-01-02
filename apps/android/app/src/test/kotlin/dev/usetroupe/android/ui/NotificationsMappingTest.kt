package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.push.NotificationChoices
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.Fixtures.HOST_A
import dev.usetroupe.android.fakes.Fixtures.HOST_B
import dev.usetroupe.android.feature.settings.notifications.NoteAction
import dev.usetroupe.android.feature.settings.notifications.NotificationSwitch
import dev.usetroupe.android.feature.settings.notifications.NotificationsNote
import dev.usetroupe.android.notifications.ComputerPush
import dev.usetroupe.android.notifications.Notifications
import dev.usetroupe.android.notifications.NotificationsState
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

class NotificationsMappingTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val saved = listOf(Fixtures.host(HOST_A, "Studio"), Fixtures.host(HOST_B, "Laptop"))
    private val chosen = NotificationsState(NotificationChoices(needsYou = true, showCommand = true), allowed = true)

    private fun page(state: NotificationsState) = NotificationsMapping.page(state, saved, canAskToUnlock = true)

    @Test
    fun aSwitchIsOnlyOnWhenAndroidAllowsIt() {
        assertEquals(setOf(NotificationSwitch.NeedsYou, NotificationSwitch.ShowCommand), page(chosen).on)
        val refused = page(chosen.copy(allowed = false))
        assertFalse(NotificationSwitch.NeedsYou in refused.on)
        assertEquals(
            listOf(NotificationsNote("Android does not let Troupe show notifications. Turn them on in the phone settings.", NoteAction.OpenPhoneSettings)),
            refused.notes,
        )
    }

    @Test
    fun beforeAnythingIsTurnedOnThereIsNothingToExplain() {
        assertEquals(emptyList<NotificationsNote>(), page(NotificationsState()).notes)
    }

    @Test
    fun aPhoneThatCannotReceiveSaysSo() {
        assertEquals(
            listOf(NotificationsNote("This phone cannot receive notifications. It needs Google Play services or a UnifiedPush app.")),
            page(chosen.copy(available = false)).notes,
        )
    }

    @Test
    fun theComputersThatCannotSendAreNamed() {
        fun notes(vararg computers: Pair<String, ComputerPush>) = page(chosen.copy(computers = mapOf(*computers))).notes
        assertEquals(
            listOf(NotificationsNote("Not on for Laptop yet. Open it here once while it is online.")),
            notes(HOST_A to ComputerPush.On, HOST_B to ComputerPush.NotReached),
        )
        assertEquals(
            listOf(NotificationsNote("Update Troupe on Studio and Laptop to get its notifications.")),
            notes(HOST_A to ComputerPush.TooOld, HOST_B to ComputerPush.TooOld),
        )
        assertEquals(
            listOf(NotificationsNote("Could not turn notifications on for Studio.", NoteAction.TryAgain)),
            notes(HOST_A to ComputerPush.Failed),
        )
    }

    @Test
    fun theSettingsRowSaysWhatIsOn() {
        assertEquals("Needs you", NotificationsMapping.summary(chosen))
        assertEquals("Needs you, failed, finished", NotificationsMapping.summary(chosen.copy(choices = NotificationChoices(true, true, true))))
        assertEquals("Off", NotificationsMapping.summary(chosen.copy(allowed = false)))
        assertEquals("Off", NotificationsMapping.summary(NotificationsState(allowed = true)))
    }

    /** The permission question comes with the first switch, never at start, and never for turning one off. */
    @Test
    fun androidIsAskedWhenASwitchGoesOn() {
        val asked = mutableListOf<NotificationChoices>()
        val phone = object : Notifications by Notifications.None {
            override val state = MutableStateFlow(NotificationsState(allowed = false))

            override fun setChoices(choices: NotificationChoices) {
                asked += choices
            }
        }
        val vm = NotificationsViewModel(phone, FakeHostsPort(saved), canAskToUnlock = true)
        assertTrue(vm.turn(NotificationSwitch.NeedsYou, on = true))
        assertFalse(vm.turn(NotificationSwitch.NeedsYou, on = false))
        phone.state.value = NotificationsState(allowed = true)
        assertFalse(vm.turn(NotificationSwitch.Finished, on = true))
        assertEquals(listOf(NotificationChoices(needsYou = true), NotificationChoices(), NotificationChoices(finished = true)), asked)
    }
}
