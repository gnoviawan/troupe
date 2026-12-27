package dev.usetroupe.android.ui

import android.Manifest
import android.content.Context
import android.content.Intent
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.host.SavedHost
import dev.usetroupe.android.core.data.push.NotificationChoices
import dev.usetroupe.android.feature.settings.SettingsCopy
import dev.usetroupe.android.feature.settings.notifications.NoteAction
import dev.usetroupe.android.feature.settings.notifications.NotificationSwitch
import dev.usetroupe.android.feature.settings.notifications.NotificationsCopy
import dev.usetroupe.android.feature.settings.notifications.NotificationsEvent
import dev.usetroupe.android.feature.settings.notifications.NotificationsNote
import dev.usetroupe.android.feature.settings.notifications.NotificationsScreen
import dev.usetroupe.android.feature.settings.notifications.NotificationsUiState
import dev.usetroupe.android.hosts.HostsPort
import dev.usetroupe.android.notifications.ComputerPush
import dev.usetroupe.android.notifications.Notifications
import dev.usetroupe.android.notifications.NotificationsState
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.stateIn

/** Settings, Notifications (mockup `s-notif`). */
class NotificationsViewModel(
    private val notifications: Notifications,
    hosts: HostsPort,
    private val canAskToUnlock: Boolean,
) : ViewModel() {
    val state: StateFlow<NotificationsUiState> = combine(notifications.state, hosts.hosts) { state, saved ->
        NotificationsMapping.page(state, saved.orEmpty(), canAskToUnlock)
    }.stateIn(viewModelScope, SharingStarted.Eagerly, NotificationsMapping.page(notifications.state.value, emptyList(), canAskToUnlock))

    /** True when Android has to be asked first: the choice is kept, and counts once Android agrees. */
    fun turn(switch: NotificationSwitch, on: Boolean): Boolean {
        val now = notifications.state.value
        notifications.setChoices(NotificationsMapping.with(now.choices, switch, on))
        return on && !now.allowed
    }

    fun recheck() = notifications.recheck()

    fun retry() = notifications.retry()
}

object NotificationsMapping {
    fun page(state: NotificationsState, saved: List<SavedHost>, canAskToUnlock: Boolean): NotificationsUiState {
        val working = state.allowed && state.available
        val choices = state.choices
        val on = buildSet {
            if (working && choices.needsYou) add(NotificationSwitch.NeedsYou)
            if (working && choices.problems) add(NotificationSwitch.Problems)
            if (working && choices.finished) add(NotificationSwitch.Finished)
            if (choices.showCommand) add(NotificationSwitch.ShowCommand)
            if (choices.answerButtons) add(NotificationSwitch.AnswerButtons)
        }
        return NotificationsUiState(on, canAskToUnlock, notes(state, saved.filterNot { it.archived }))
    }

    private fun notes(state: NotificationsState, saved: List<SavedHost>): List<NotificationsNote> {
        fun named(push: ComputerPush) = saved.filter { state.computers[it.hostId] == push }.map { it.name }.ifEmpty { null }
        return when {
            !state.available -> listOf(NotificationsNote(NotificationsCopy.NO_PUSH))
            !state.choices.any -> emptyList()
            !state.allowed -> listOf(NotificationsNote(NotificationsCopy.PHONE_OFF, NoteAction.OpenPhoneSettings))
            else -> listOfNotNull(
                named(ComputerPush.Failed)?.let { NotificationsNote(NotificationsCopy.failed(it), NoteAction.TryAgain) },
                named(ComputerPush.NotReached)?.let { NotificationsNote(NotificationsCopy.notReached(it)) },
                named(ComputerPush.TooOld)?.let { NotificationsNote(NotificationsCopy.tooOld(it)) },
            )
        }
    }

    fun with(choices: NotificationChoices, switch: NotificationSwitch, on: Boolean): NotificationChoices = when (switch) {
        NotificationSwitch.NeedsYou -> choices.copy(needsYou = on)
        NotificationSwitch.Problems -> choices.copy(problems = on)
        NotificationSwitch.Finished -> choices.copy(finished = on)
        NotificationSwitch.ShowCommand -> choices.copy(showCommand = on)
        NotificationSwitch.AnswerButtons -> choices.copy(answerButtons = on)
    }

    /** The value of the Settings row: "Needs you, failed". */
    fun summary(state: NotificationsState): String {
        val choices = state.choices
        val words = listOfNotNull(
            "needs you".takeIf { choices.needsYou },
            "failed".takeIf { choices.problems },
            "finished".takeIf { choices.finished },
        )
        if (words.isEmpty() || !state.allowed || !state.available) return SettingsCopy.NOTIFICATIONS_NONE
        return words.joinToString().replaceFirstChar(Char::uppercaseChar)
    }
}

/** The page with Android's permission question, which comes when a switch goes on and never before. */
@Composable
fun NotificationsRoute(model: NotificationsViewModel, onBack: () -> Unit) {
    val state by model.state.collectAsStateWithLifecycle()
    val context = LocalContext.current
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { model.recheck() }
    LifecycleResumeEffect(model) {
        model.recheck()
        onPauseOrDispose {}
    }
    NotificationsScreen(state) { event ->
        when (event) {
            NotificationsEvent.Back -> onBack()
            is NotificationsEvent.Turn ->
                if (model.turn(event.switch, event.on) && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    ask.launch(Manifest.permission.POST_NOTIFICATIONS)
                }
            is NotificationsEvent.Act -> when (event.action) {
                NoteAction.OpenPhoneSettings -> openNotificationSettings(context)
                NoteAction.TryAgain -> model.retry()
            }
        }
    }
}

private fun openNotificationSettings(context: Context) {
    context.startActivity(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName))
}
