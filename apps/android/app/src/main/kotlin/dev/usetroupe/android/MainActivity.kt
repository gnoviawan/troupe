package dev.usetroupe.android

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.browser.customtabs.CustomTabsIntent
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.core.net.toUri
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.composer.LocalDictationSettings
import dev.usetroupe.android.feature.chat.composer.dictationLanguageName
import dev.usetroupe.android.feature.chat.transcript.media.LocalMediaLoader
import dev.usetroupe.android.nav.AppViewModels
import dev.usetroupe.android.nav.TroupeApp
import dev.usetroupe.android.nav.computerRows
import dev.usetroupe.android.ui.AboutThisPhone
import dev.usetroupe.android.ui.ChatViewModel
import dev.usetroupe.android.ui.ConnectionReport
import dev.usetroupe.android.ui.ConnectorsViewModel
import dev.usetroupe.android.ui.FilesViewModel
import dev.usetroupe.android.ui.GithubViewModel
import dev.usetroupe.android.ui.HomeViewModel
import dev.usetroupe.android.ui.HostsViewModel
import dev.usetroupe.android.ui.LauncherViewModel
import dev.usetroupe.android.ui.SettingsViewModel
import dev.usetroupe.android.ui.ShellMapping
import dev.usetroupe.android.ui.ShellViewModel
import dev.usetroupe.android.ui.TerminalViewModel
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.flow.combine

/**
 * The only activity. It builds the screen models from the [AppGraph], opens Connect sign-in in
 * a Custom Tab, polls the sign-in when the user comes back, and hands pairing links (App Link or
 * `troupe://pair`) to the hosts model.
 */
class MainActivity : ComponentActivity() {
    private val container: AppGraph get() = (application as TroupeApplication).container
    private var hosts: HostsViewModel? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        val c = container
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.STARTED) {
                c.signInUrls.collect(::openCustomTab)
            }
        }
        setContent {
            val dark = c.appearance.mode.collectAsStateWithLifecycle().value.isDark(isSystemInDarkTheme())
            LaunchedEffect(dark) { followTheme(dark) }
            TroupeTheme(dark = dark) {
                val hostsVm = viewModel { HostsViewModel(c.hosts, c.sessions, c.signIn, c.appState, offlineChats = c.offlineChats, deviceName = c.deviceName) }
                val computerName = remember { combine(c.hosts.hosts, c.sessions.activeHostId) { hosts, id -> hosts?.firstOrNull { it.hostId == id }?.name } }
                val connectorsVm = viewModel { ConnectorsViewModel(c.sessions) }
                LaunchedEffect(connectorsVm, dark) { connectorsVm.follow(dark) }
                LaunchedEffect(connectorsVm) { followSignIns(connectorsVm) }
                val launcherVm = viewModel {
                    LauncherViewModel(
                        c.sessions,
                        computerName = computerName,
                        lastPicks = c.launchPicks,
                        drafts = c.drafts,
                        connectors = connectorsVm,
                    )
                }
                val shellVm = viewModel { ShellViewModel(c.sessions, c.hosts, c.appState, starts = launcherVm.starts) }
                val vms = AppViewModels(
                    hosts = hostsVm,
                    shell = shellVm,
                    home = viewModel { HomeViewModel(c.sessions, shellVm.state, shellVm.failures) },
                    chat = viewModel {
                        ChatViewModel(
                            c.sessions,
                            c.appState,
                            starts = launcherVm.starts,
                            drafts = c.drafts,
                            computerName = computerName,
                            connectors = connectorsVm,
                        )
                    },
                    launcher = launcherVm,
                    connectors = connectorsVm,
                    settings = viewModel {
                        SettingsViewModel(
                            settings = c.settings,
                            hosts = c.hosts,
                            sessions = c.sessions,
                            appearance = c.appearance,
                            about = AboutThisPhone(
                                deviceName = c.deviceName,
                                version = BuildConfig.VERSION_NAME,
                                build = BuildConfig.VERSION_CODE.toString(),
                                os = "Android ${Build.VERSION.RELEASE}",
                            ),
                            computers = hostsVm.picker.map { picker -> picker.hosts.map(ShellMapping::settingsComputer) },
                            rows = computerRows,
                            connectionReport = { ConnectionReport.build(c.hosts, c.sessions) },
                            dictationLanguage = c.dictation.language.map { dictationLanguageName(applicationContext, it) },
                        )
                    },
                    files = viewModel { FilesViewModel(c.sessions, computerName = { shellVm.state.value.host?.name }) },
                    github = viewModel { GithubViewModel(c.sessions, computerName = { shellVm.state.value.host?.name }) },
                    terminal = viewModel { TerminalViewModel(c.sessions, c.terminals, c.terminalNotes, shellVm.state) },
                )
                LaunchedEffect(hostsVm) {
                    hosts = hostsVm
                    // A cold start from a pairing link; a recreated activity already handled it.
                    if (savedInstanceState == null) intent?.let(::handleLink)
                }
                CompositionLocalProvider(LocalDictationSettings provides c.dictation, LocalMediaLoader provides vms.chat.mediaLoader) {
                    TroupeApp(
                        vms = vms,
                        lastChat = { c.appState.load().chatId },
                        onOpenUrl = ::openExternal,
                        onExit = { moveTaskToBack(true) },
                    )
                }
            }
        }
    }

    /** Opens the sign-in page of a connector, and comes back in front of the browser when it is done. */
    private fun CoroutineScope.followSignIns(connectors: ConnectorsViewModel) {
        launch { connectors.signInPages.collect(::openCustomTab) }
        launch {
            // Android refuses this when the browser is in a task of its own; then its page comes back.
            connectors.signedIn.collect { startActivity(inFront(this@MainActivity)) }
        }
    }

    /** Status and navigation bar icons that read on the theme's background. */
    private fun followTheme(dark: Boolean) {
        val bars = if (dark) {
            SystemBarStyle.dark(Color.TRANSPARENT)
        } else {
            SystemBarStyle.light(Color.TRANSPARENT, Color.TRANSPARENT)
        }
        enableEdgeToEdge(statusBarStyle = bars, navigationBarStyle = bars)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleLink(intent)
    }

    override fun onResume() {
        super.onResume()
        hosts?.onResume()
    }

    override fun onStop() {
        super.onStop()
        container.drafts?.flush()
    }

    private fun handleLink(intent: Intent) {
        if (intent.action != Intent.ACTION_VIEW) return
        val uri = intent.dataString ?: return
        hosts?.onDeepLink(uri)
    }

    private fun openCustomTab(url: String) {
        try {
            CustomTabsIntent.Builder().setShowTitle(true).build().launchUrl(this, url.toUri())
        } catch (_: ActivityNotFoundException) {
            openExternal(url)
        }
    }

    private fun openExternal(url: String) {
        try {
            startActivity(Intent(Intent.ACTION_VIEW, url.toUri()))
        } catch (_: ActivityNotFoundException) {
            // No browser: nothing to open it with.
        }
    }

    companion object {
        /** The app as it was, without a browser tab that lies over it. */
        internal fun inFront(context: Context): Intent = Intent(context, MainActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
    }
}
