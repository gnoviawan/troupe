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
import androidx.activity.viewModels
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
import dev.usetroupe.android.core.design.DarkBars
import dev.usetroupe.android.core.design.LocalDarkBars
import dev.usetroupe.android.core.design.PhoneClock
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.composer.LocalDictationSettings
import dev.usetroupe.android.feature.chat.composer.dictationLanguageName
import dev.usetroupe.android.feature.chat.transcript.media.LocalMediaLoader
import dev.usetroupe.android.nav.AppViewModels
import dev.usetroupe.android.nav.TroupeApp
import dev.usetroupe.android.nav.computerRows
import dev.usetroupe.android.nav.phoneRows
import dev.usetroupe.android.notifications.AndroidNoticeBoard
import dev.usetroupe.android.notifications.ChatPlace
import dev.usetroupe.android.notifications.NoticeTap
import dev.usetroupe.android.notifications.NoticeTaps
import dev.usetroupe.android.ui.AboutThisPhone
import dev.usetroupe.android.ui.ChatViewModel
import dev.usetroupe.android.ui.ConnectionReport
import dev.usetroupe.android.ui.ConnectorsViewModel
import dev.usetroupe.android.ui.FilesViewModel
import dev.usetroupe.android.ui.GithubViewModel
import dev.usetroupe.android.ui.HomeViewModel
import dev.usetroupe.android.ui.HostsViewModel
import dev.usetroupe.android.ui.LauncherViewModel
import dev.usetroupe.android.ui.LoopbackCallback
import dev.usetroupe.android.ui.NotificationsViewModel
import dev.usetroupe.android.ui.OkHttpWebMedia
import dev.usetroupe.android.ui.RetrieverVideoReader
import dev.usetroupe.android.ui.SettingsViewModel
import dev.usetroupe.android.ui.ShellMapping
import dev.usetroupe.android.ui.ShellViewModel
import dev.usetroupe.android.ui.TerminalViewModel
import dev.usetroupe.android.ui.replyMediaLoader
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
    private val noticeTaps: NoticeTaps by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        val c = container
        // Before the first screen, so a cold start opens this chat's computer and not the last one.
        if (savedInstanceState == null && !intent.isFromRecents) NoticeTap.placeOf(intent)?.let(noticeTaps::tap)
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.STARTED) {
                c.signInUrls.collect(::openCustomTab)
            }
        }
        setContent {
            val dark = c.appearance.mode.collectAsStateWithLifecycle().value.isDark(isSystemInDarkTheme())
            val darkBars = remember { DarkBars() }
            LaunchedEffect(dark, darkBars.status, darkBars.navigation) { followTheme(dark || darkBars.status, dark || darkBars.navigation) }
            TroupeTheme(dark = dark) {
                val hostsVm = viewModel {
                    HostsViewModel(
                        c.hosts,
                        c.sessions,
                        c.signIn,
                        c.appState,
                        offlineChats = c.offlineChats,
                        deviceName = c.deviceName,
                        askedFor = { noticeTaps.pending.value?.hostId },
                    )
                }
                val computerName = remember { combine(c.hosts.hosts, c.sessions.activeHostId) { hosts, id -> hosts?.firstOrNull { it.hostId == id }?.name } }
                val connectorsVm = viewModel { ConnectorsViewModel(c.sessions, LoopbackCallback()) }
                LaunchedEffect(connectorsVm, dark) { connectorsVm.follow(dark) }
                LaunchedEffect(connectorsVm) { followSignIns(connectorsVm) }
                val launcherVm = viewModel {
                    LauncherViewModel(
                        c.sessions,
                        computerName = computerName,
                        lastPicks = c.launchPicks,
                        modelUses = c.modelUses,
                        drafts = c.drafts,
                        connectors = connectorsVm,
                    )
                }
                val shellVm = viewModel { ShellViewModel(c.sessions, c.hosts, c.appState, starts = launcherVm.starts) }
                val vms = AppViewModels(
                    hosts = hostsVm,
                    shell = shellVm,
                    home = viewModel { HomeViewModel(c.sessions, shellVm.state, shellVm.projectChanges, shellVm.failures, shellVm.seen) },
                    chat = viewModel {
                        ChatViewModel(
                            c.sessions,
                            c.appState,
                            starts = launcherVm.starts,
                            drafts = c.drafts,
                            computerName = computerName,
                            connectors = connectorsVm,
                            modelUses = c.modelUses,
                            mediaLoader = c.media ?: replyMediaLoader(c.sessions, OkHttpWebMedia(), RetrieverVideoReader),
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
                            phoneRows = phoneRows(c.notifications.state),
                            connectionReport = { ConnectionReport.build(c.hosts, c.sessions) },
                            dictationLanguage = c.dictation.language.map { dictationLanguageName(applicationContext, it) },
                        )
                    },
                    files = viewModel { FilesViewModel(c.sessions, computerName = { shellVm.state.value.host?.name }, drafts = c.drafts) },
                    github = viewModel { GithubViewModel(c.sessions, computerName = { shellVm.state.value.host?.name }) },
                    terminal = viewModel { TerminalViewModel(c.sessions, c.terminals, c.terminalNotes, shellVm.state) },
                    notifications = viewModel {
                        NotificationsViewModel(c.notifications, c.hosts, canAskToUnlock = AndroidNoticeBoard.canAskToUnlock)
                    },
                )
                LaunchedEffect(hostsVm) {
                    hosts = hostsVm
                    // A cold start from a pairing link; a recreated activity already handled it.
                    if (savedInstanceState == null) intent?.let(::handleLink)
                }
                CompositionLocalProvider(
                    LocalDictationSettings provides c.dictation,
                    LocalMediaLoader provides vms.chat.mediaLoader,
                    LocalDarkBars provides darkBars,
                ) {
                    TroupeApp(
                        vms = vms,
                        lastChat = { c.appState.load().chatId },
                        onOpenUrl = ::openExternal,
                        onExit = { moveTaskToBack(true) },
                        noticeTaps = noticeTaps,
                        onShowing = { chatId ->
                            val hostId = c.sessions.activeHostId.value
                            c.notifications.showing(if (chatId == null || hostId == null) null else ChatPlace(hostId, chatId))
                        },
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

    /** Status and navigation bar icons that read on what is behind them: the theme's background, or a scrim. */
    private fun followTheme(darkStatus: Boolean, darkNavigation: Boolean) {
        fun bar(dark: Boolean) = if (dark) SystemBarStyle.dark(Color.TRANSPARENT) else SystemBarStyle.light(Color.TRANSPARENT, Color.TRANSPARENT)
        enableEdgeToEdge(statusBarStyle = bar(darkStatus), navigationBarStyle = bar(darkNavigation))
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        NoticeTap.placeOf(intent)?.let(noticeTaps::tap)
        handleLink(intent)
    }

    override fun onStart() {
        PhoneClock.read(this)
        super.onStart()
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

    /** Reopened from Recents, where Android repeats the intent the app was first started with. */
    private val Intent.isFromRecents: Boolean get() = flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0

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
