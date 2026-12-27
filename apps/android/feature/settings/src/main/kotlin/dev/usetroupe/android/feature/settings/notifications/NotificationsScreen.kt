package dev.usetroupe.android.feature.settings.notifications

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.settings.SettingsCopy
import dev.usetroupe.android.feature.settings.SettingsSwitch

enum class NotificationSwitch { NeedsYou, Problems, Finished, ShowCommand, AnswerButtons }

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
    /** Android can ask for the unlock before a button runs; without it there is no row for the buttons. */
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
    const val BUTTONS = "Allow and Reject buttons"
    const val BUTTONS_DETAIL = "Android asks you to unlock first"
    const val BUTTONS_REJECT_ONLY = "Only Reject, until the command shows too"

    const val PHONE_OFF = "Android does not let Troupe show notifications. Turn them on in the phone settings."
    const val NO_PUSH = "This phone cannot receive notifications. It needs Google Play services."

    fun notReached(computers: List<String>): String = "Not on for ${names(computers)} yet. Open it here once while it is online."

    fun tooOld(computers: List<String>): String = "Update Troupe on ${names(computers)} to get its notifications."

    fun failed(computers: List<String>): String = "Could not turn notifications on for ${names(computers)}."

    private fun names(computers: List<String>): String =
        if (computers.size < 2) computers.joinToString() else computers.dropLast(1).joinToString() + " and " + computers.last()
}

/** Settings, Notifications (mockup `s-notif`): what to tell, and what a locked phone may show. */
@Composable
fun NotificationsScreen(state: NotificationsUiState, onEvent: (NotificationsEvent) -> Unit) {
    val colors = TroupeTheme.colors
    Column(Modifier.fillMaxSize().background(colors.background).windowInsetsPadding(WindowInsets.safeDrawing)) {
        TopBar { onEvent(NotificationsEvent.Back) }
        Column(
            Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()).widthIn(max = 640.dp).padding(bottom = 24.dp),
        ) {
            Text(
                NotificationsCopy.LEAD,
                style = text(14f, 20f),
                color = colors.mutedForeground,
                modifier = Modifier.padding(start = 28.dp, end = 28.dp, bottom = 8.dp),
            )
            state.notes.forEach { note -> Note(note, onEvent) }

            @Composable
            fun Line(switch: NotificationSwitch, title: String, detail: String, enabled: Boolean = true) =
                SwitchLine(title, detail, on = switch in state.on, enabled = enabled) { onEvent(NotificationsEvent.Turn(switch, it)) }

            Line(NotificationSwitch.NeedsYou, NotificationsCopy.NEEDS_YOU, NotificationsCopy.NEEDS_YOU_DETAIL)
            Line(NotificationSwitch.Problems, NotificationsCopy.PROBLEMS, NotificationsCopy.PROBLEMS_DETAIL)
            Line(NotificationSwitch.Finished, NotificationsCopy.FINISHED, NotificationsCopy.FINISHED_DETAIL)
            Text(
                NotificationsCopy.LOCK_SCREEN,
                style = text(13f, 18f).copy(fontWeight = FontWeight.Medium),
                color = colors.mutedForeground,
                modifier = Modifier.padding(start = 28.dp, end = 28.dp, top = 20.dp, bottom = 2.dp).semantics { heading() },
            )
            Line(NotificationSwitch.ShowCommand, NotificationsCopy.SHOW_COMMAND, NotificationsCopy.SHOW_COMMAND_DETAIL, state.lockScreenEnabled)
            if (state.canAskToUnlock) {
                val detail = if (NotificationSwitch.ShowCommand in state.on) NotificationsCopy.BUTTONS_DETAIL else NotificationsCopy.BUTTONS_REJECT_ONLY
                Line(NotificationSwitch.AnswerButtons, NotificationsCopy.BUTTONS, detail, state.lockScreenEnabled)
            }
        }
    }
}

@Composable
private fun TopBar(onBack: () -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(start = 4.dp, end = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            Modifier
                .size(48.dp)
                .clip(TroupeRadii.XlShape)
                .clickable(role = Role.Button, onClick = onBack)
                .semantics { contentDescription = SettingsCopy.BACK },
            contentAlignment = Alignment.Center,
        ) {
            Icon(TroupeIcons.ArrowLeft, contentDescription = null, tint = colors.foreground, modifier = Modifier.size(20.dp))
        }
        Text(
            NotificationsCopy.TITLE,
            style = text(17f, 24f).copy(fontWeight = FontWeight.SemiBold, letterSpacing = (-0.1).sp),
            color = colors.foreground,
            modifier = Modifier.semantics { heading() },
        )
    }
}

@Composable
private fun Note(note: NotificationsNote, onEvent: (NotificationsEvent) -> Unit) {
    Column(
        Modifier.fillMaxWidth().padding(start = 28.dp, end = 18.dp, top = 4.dp, bottom = 12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(note.text, style = text(14f, 20f), color = TroupeTheme.colors.foreground)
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

/** `.sr`: the whole row toggles its switch; a screen reader hears one switch. */
@Composable
private fun SwitchLine(title: String, detail: String, on: Boolean, enabled: Boolean, onChange: (Boolean) -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .alpha(if (enabled) 1f else 0.5f)
            .clickable(enabled = enabled, role = Role.Switch) { onChange(!on) }
            .semantics(mergeDescendants = true) {
                role = Role.Switch
                toggleableState = ToggleableState(on)
                stateDescription = if (on) "On" else "Off"
                if (!enabled) disabled()
            }
            .heightIn(min = 52.dp)
            .padding(start = 28.dp, end = 18.dp, top = 6.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Text(title, style = text(15f, 21f), color = colors.foreground)
            Text(detail, style = text(14f, 19f), color = colors.mutedForeground)
        }
        SettingsSwitch(on, Modifier.clearAndSetSemantics {})
    }
}

/** The mockup's sizes on the app's typeface; the type roles of `core/design` have no 14/19. */
@Composable
private fun text(size: Float, line: Float): TextStyle = TroupeTheme.typography.caption.copy(fontSize = size.sp, lineHeight = line.sp)
