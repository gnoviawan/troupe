package dev.usetroupe.android

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.uikit.OnFocusBehavior
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.ComposeUIViewController
import dev.usetroupe.android.connect.SignInState
import dev.usetroupe.android.core.design.PhoneClock
import dev.usetroupe.android.core.design.ToastMessage
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeToast
import dev.usetroupe.android.core.design.read
import dev.usetroupe.android.core.net.log.ConnectionLog
import dev.usetroupe.android.nav.AppRoot
import dev.usetroupe.android.notifications.NoticeTaps
import dev.usetroupe.android.platform.ApplePhone
import dev.usetroupe.android.platform.ApplePhoneServices
import dev.usetroupe.android.platform.BackgroundTime
import dev.usetroupe.android.ui.HostsViewModel
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import platform.UIKit.UIStatusBarStyle
import platform.UIKit.UIStatusBarStyleDarkContent
import platform.UIKit.UIStatusBarStyleLightContent
import platform.UIKit.UITraitCollection
import platform.UIKit.UIUserInterfaceStyle
import platform.UIKit.UIViewAutoresizingFlexibleHeight
import platform.UIKit.UIViewAutoresizingFlexibleWidth
import platform.UIKit.UIViewController
import platform.UIKit.addChildViewController
import platform.UIKit.didMoveToParentViewController

/** The app on an iPhone, one for the process. `apps/ios` opens its window and tells it what iOS says. */
object PhoneApp {
    private val services: ApplePhoneServices by lazy {
        ConnectionLog.sink = { line -> println("${ConnectionLog.TAG}: $line") }
        ApplePhoneServices()
    }
    private val graph: AppGraph by lazy { AppContainer(services) }
    private val scope = MainScope()
    private var hosts: HostsViewModel? = null

    /** A link the app was opened with, before its first screen. */
    private var link: String? = null

    fun window(): UIViewController = AppController(graph, services) { model ->
        hosts = model
        link?.let(model::onDeepLink)
        link = null
    }

    /** `troupe://pair#...`, or the same page of app.usetroupe.dev as a universal link. */
    fun open(url: String) {
        val model = hosts
        if (model == null) link = url else model.onDeepLink(url)
    }

    fun shown() {
        PhoneClock.read()
        services.foreground.setForeground(true)
    }

    fun active() {
        hosts?.onResume()
    }

    fun hidden() {
        services.foreground.setForeground(false)
        // iOS can stop the app as soon as this returns, and the drafts are written after it.
        val time = BackgroundTime()
        val written = graph.drafts?.flush()
        scope.launch {
            time.use {
                // For the computers, which hear that the app is gone.
                delay(2.seconds)
                written?.join()
            }
        }
    }
}

/** Holds the Compose page and tells the system what stands under the clock: the app has a theme of its own. */
private class AppController(
    private val graph: AppGraph,
    private val services: ApplePhoneServices,
    private val onHosts: (HostsViewModel) -> Unit,
) : UIViewController(nibName = null, bundle = null) {
    private val scope = MainScope()
    private var clockIsLight = true
    private val noticeTaps = NoticeTaps()
    private var phoneIsDark by mutableStateOf(true)
    private var said by mutableStateOf<ToastMessage?>(null)
    private val phone = ApplePhone(this, show = { line -> said = ToastMessage((said?.id ?: 0) + 1, line) }, theme = ::follow)

    private val page: UIViewController = ComposeUIViewController(
        configure = {
            // Every screen makes room for the keyboard itself.
            onFocusBehavior = OnFocusBehavior.DoNothing
        },
    ) {
        Box(Modifier.fillMaxSize()) {
            AppRoot(graph, services, phone, noticeTaps, onHosts = onHosts, onExit = {}, phoneIsDark = phoneIsDark)
            TroupeTheme { TroupeToast(said, onGone = { said = null }, Modifier.align(Alignment.BottomCenter).navigationBarsPadding().padding(horizontal = 8.dp).padding(bottom = 72.dp)) }
        }
    }

    override fun viewDidLoad() {
        super.viewDidLoad()
        readTheme()
        // Before the first frame: a page to open is not said twice.
        scope.launch { graph.signInUrls.collect(phone::openSignIn) }
        scope.launch { graph.signIn.state.collect { if (it == SignInState.Done) phone.closeSignIn() } }
        addChildViewController(page)
        page.view.setFrame(view.bounds)
        page.view.autoresizingMask = UIViewAutoresizingFlexibleWidth or UIViewAutoresizingFlexibleHeight
        view.addSubview(page.view)
        page.didMoveToParentViewController(this)
    }

    override fun traitCollectionDidChange(previousTraitCollection: UITraitCollection?) {
        super.traitCollectionDidChange(previousTraitCollection)
        readTheme()
    }

    private fun readTheme() {
        phoneIsDark = traitCollection.userInterfaceStyle == UIUserInterfaceStyle.UIUserInterfaceStyleDark
    }

    /** The keyboard, the selection handles and the menus of the system take the theme from here. It is set on the page, so this controller still hears the phone's own. */
    private fun follow(darkStatusBar: Boolean, darkNavigationBar: Boolean) {
        page.overrideUserInterfaceStyle =
            if (darkStatusBar && darkNavigationBar) UIUserInterfaceStyle.UIUserInterfaceStyleDark else UIUserInterfaceStyle.UIUserInterfaceStyleLight
        clockIsLight = darkStatusBar
        setNeedsStatusBarAppearanceUpdate()
    }

    override fun preferredStatusBarStyle(): UIStatusBarStyle = if (clockIsLight) UIStatusBarStyleLightContent else UIStatusBarStyleDarkContent
}
