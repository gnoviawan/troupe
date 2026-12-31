package dev.usetroupe.android.nav

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import dev.usetroupe.android.feature.hosts.HostPickerEvent
import dev.usetroupe.android.feature.hosts.OfflineHostEvent
import dev.usetroupe.android.feature.projects.shell.ShellEvent
import dev.usetroupe.android.platform.Phone
import dev.usetroupe.android.ui.ChatViewModel
import dev.usetroupe.android.ui.ConnectorsViewModel
import dev.usetroupe.android.ui.FilesViewModel
import dev.usetroupe.android.ui.GithubViewModel
import dev.usetroupe.android.ui.HomeViewModel
import dev.usetroupe.android.ui.HostsViewModel
import dev.usetroupe.android.ui.LauncherViewModel
import dev.usetroupe.android.ui.NotificationsViewModel
import dev.usetroupe.android.ui.SettingsViewModel
import dev.usetroupe.android.ui.ShellViewModel
import dev.usetroupe.android.ui.TerminalViewModel

/** The screen models the app shows; one of each per activity. */
class AppViewModels(
    val hosts: HostsViewModel,
    val shell: ShellViewModel,
    val home: HomeViewModel,
    val chat: ChatViewModel,
    val launcher: LauncherViewModel,
    val connectors: ConnectorsViewModel,
    val settings: SettingsViewModel,
    val terminal: TerminalViewModel,
    val files: FilesViewModel,
    val github: GithubViewModel,
    val notifications: NotificationsViewModel,
)

/** What every feature's pages get: the screen models, the back stacks and the phone around the app. */
internal class NavScope(
    val vms: AppViewModels,
    val nav: AppNav,
    val phone: Phone,
    /** Stands in for the camera in tests. */
    val scanPreview: (@Composable (Modifier, Boolean, (String) -> Unit) -> Unit)?,
) {
    val onShell: (ShellEvent) -> Unit = { event ->
        if (event is ShellEvent.SelectHost) vms.hosts.onPicker(HostPickerEvent.SelectHost(event.hostId))
        if (event == ShellEvent.TryAgain) vms.hosts.onOffline(OfflineHostEvent.Retry)
        vms.shell.onEvent(event)
    }

    /**
     * The one way to a new chat: Home with its composer open in [projectId], null for a quick chat, on
     * what waits there or on what [fill] puts in it. For a project that takes no chats it is a quick
     * chat: the words stay out of another project's draft, and the reader can pick where they go.
     */
    suspend fun startChat(projectId: String?, fill: LauncherViewModel.(projectId: String?) -> Unit = { open(it) }) {
        val target = projectId?.takeIf { id -> vms.shell.state.value.projects.any { it.id == id && it.startsChats } }
        // First the words, then Home: it finds its composer in this project already and leaves it alone.
        vms.launcher.fill(target)
        vms.shell.composeIn(target)
        nav.openComposer()
    }

    val openUrl: (String) -> Unit = phone::openUrl

    fun copy(text: String, secret: Boolean = false) = phone.copy(text, secret)

    fun share(text: String) = phone.share(text)
}
