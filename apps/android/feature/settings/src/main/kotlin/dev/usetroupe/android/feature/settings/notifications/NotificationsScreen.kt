package dev.usetroupe.android.feature.settings.notifications

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.LocalRowEnd
import dev.usetroupe.android.core.design.LocalTextEdge
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetSwitchRow
import dev.usetroupe.android.feature.settings.SettingsPageFrame

enum class NotificationSwitch { NeedsYou, Problems, Finished, ShowCommand, RejectButton }

/** Why notifications do not come, and the button that helps. */
@Immutable
data class NotificationsNote(val text: String, val action: NoteAction? = null)

enum class NoteAction(val label: String) {
    OpenPhoneSettings("Open phone settings"),
    TryAgain("Try again"),
}

@Immutable
data class NotificationsUiState(
    /** The switches that are on. */
    val on: Set<NotificationSwitch> = emptySet(),
    /** Android can ask for the unlock before a button runs; without it there is no row for the button. */
    val canAskToUnlock: Boolean = true,
    val notes: List<NotificationsNote> = emptyList(),
) {
    /** The lock screen rows change the "needs you" notification, so they wait for it. */
    val lockScreenEnabled: Boolean get() = NotificationSwitch.NeedsYou in on
}

sealed interface NotificationsEvent {
    data object Back : NotificationsEvent

    data class Turn(val switch: NotificationSwitch, val on: Boolean) : NotificationsEvent

    data class Act(val action: NoteAction) : NotificationsEvent
}

object NotificationsCopy {
    const val TITLE = "Notifications"
    /** The value of the row on Settings when no kind is on. */
    const val OFF = "Off"
    const val LEAD = "On this phone, for every computer."
    const val NEEDS_YOU = "Needs you"
    const val NEEDS_YOU_DETAIL = "A question, a plan or a command to allow"
    const val PROBLEMS = "Failed or at a limit"
    const val PROBLEMS_DETAIL = "The work stopped before the end"
    const val FINISHED = "Finished"
    const val FINISHED_DETAIL = "The agent is done and you were away"
    const val LOCK_SCREEN = "Lock screen"
    const val SHOW_COMMAND = "Show the command"
    const val SHOW_COMMAND_DETAIL = "Off means only the chat title"
    const val REJECT = "Reject button"
    const val REJECT_DETAIL = "Android asks you to unlock first"

    const val PHONE_OFF = "Android does not let Troupe show notifications. Turn them on in the phone settings."
    const val NO_PUSH = "This phone cannot receive notifications. It needs Google Play services or a UnifiedPush app."

    fun notReached(computers: List<String>): String = "Not on for ${names(computers)} yet. Open it here once while it is online."

    fun tooOld(computers: List<String>): String = "Update Troupe on ${names(computers)} to get its notifications."

    fun failed(computers: List<String>): String = "Could not turn notifications on for ${names(computers)}."

    private fun names(computers: List<String>): String =
        if (computers.size < 2) computers.joinToString() else computers.dropLast(1).joinToString() + " and " + computers.last()
}

/** Settings, Notifications (mockup `s-notif`): what to tell, and what a locked phone may show. */
@Composable
fun NotificationsScreen(state: NotificationsUiState, onEvent: (NotificationsEvent) -> Unit) {
    @Composable
    fun Line(switch: NotificationSwitch, title: String, detail: String, enabled: Boolean = true) =
        SheetSwitchRow(title, switch in state.on, { onEvent(NotificationsEvent.Turn(switch, it)) }, subtitle = detail, enabled = enabled)

    SettingsPageFrame(NotificationsCopy.TITLE, onBack = { onEvent(NotificationsEvent.Back) }) {
        Text(
            NotificationsCopy.LEAD,
            style = TroupeTheme.typography.listSecond.copy(lineHeight = 20.sp),
            color = TroupeTheme.colors.mutedForeground,
            modifier = Modifier.padding(start = LocalTextEdge.current, end = LocalTextEdge.current, bottom = 8.dp),
        )
        state.notes.forEach { note -> Note(note, onEvent) }
        Line(NotificationSwitch.NeedsYou, NotificationsCopy.NEEDS_YOU, NotificationsCopy.NEEDS_YOU_DETAIL)
        Line(NotificationSwitch.Problems, NotificationsCopy.PROBLEMS, NotificationsCopy.PROBLEMS_DETAIL)
        Line(NotificationSwitch.Finished, NotificationsCopy.FINISHED, NotificationsCopy.FINISHED_DETAIL)
        SectionLabel(NotificationsCopy.LOCK_SCREEN, top = 20.dp)
        Line(NotificationSwitch.ShowCommand, NotificationsCopy.SHOW_COMMAND, NotificationsCopy.SHOW_COMMAND_DETAIL, state.lockScreenEnabled)
        if (state.canAskToUnlock) {
            Line(NotificationSwitch.RejectButton, NotificationsCopy.REJECT, NotificationsCopy.REJECT_DETAIL, state.lockScreenEnabled)
        }
    }
}

@Composable
private fun Note(note: NotificationsNote, onEvent: (NotificationsEvent) -> Unit) {
    Column(
        Modifier.fillMaxWidth().padding(start = LocalTextEdge.current, end = LocalRowEnd.current, top = 4.dp, bottom = 12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(note.text, style = TroupeTheme.typography.listSecond, color = TroupeTheme.colors.foreground)
        note.action?.let { action ->
            TroupeButton(
                text = action.label,
                onClick = { onEvent(NotificationsEvent.Act(action)) },
                variant = TroupeButtonVariant.Secondary,
                size = TroupeButtonSize.Touch,
            )
        }
    }
}
