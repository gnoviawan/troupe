package dev.usetroupe.android.nav

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.PersistableBundle
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import dev.usetroupe.android.feature.hosts.HostPickerEvent
import dev.usetroupe.android.feature.hosts.OfflineHostEvent
import dev.usetroupe.android.feature.projects.shell.ShellEvent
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
    val context: Context,
    val openUrl: (String) -> Unit,
    /** Leaves the app, as back on Home does. */
    val exit: () -> Unit,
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
     * what waits there or on what [fill] puts in it. A project that takes no chats leaves the composer
     * where it is.
     */
    suspend fun startChat(projectId: String?, fill: LauncherViewModel.(projectId: String?) -> Unit = { open(it) }) {
        val shell = vms.shell.state.value
        val target = if (projectId == null || shell.projects.any { it.id == projectId && it.startsChats }) projectId else shell.composerTarget.projectId
        // First the words, then Home: it finds its composer in this project already and leaves it alone.
        vms.launcher.fill(target)
        vms.shell.composeIn(target)
        nav.openComposer()
    }

    fun copy(text: String, secret: Boolean = false) = context.copyText(text, secret)

    fun share(text: String) {
        val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
        context.startActivity(Intent.createChooser(send, null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }
}

/** Puts [text] in the clipboard. A [secret] is hidden in the preview the system shows and kept out of a keyboard's history. */
internal fun Context.copyText(text: String, secret: Boolean) {
    val clip = ClipData.newPlainText("Troupe", text)
    if (secret && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        clip.description.extras = PersistableBundle().apply { putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, true) }
    }
    getSystemService(ClipboardManager::class.java)?.setPrimaryClip(clip)
}
