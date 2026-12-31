package dev.usetroupe.android.shared

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.window.ComposeUIViewController
import dev.usetroupe.android.core.design.DarkBars
import dev.usetroupe.android.core.design.LocalDarkBars
import dev.usetroupe.android.core.design.TroupeTheme
import platform.UIKit.UIStatusBarStyle
import platform.UIKit.UIStatusBarStyleDarkContent
import platform.UIKit.UIStatusBarStyleLightContent
import platform.UIKit.UIUserInterfaceStyle
import platform.UIKit.UIViewAutoresizingFlexibleHeight
import platform.UIKit.UIViewAutoresizingFlexibleWidth
import platform.UIKit.UIViewController
import platform.UIKit.addChildViewController
import platform.UIKit.didMoveToParentViewController
import platform.UIKit.setNeedsStatusBarAppearanceUpdate

/** The whole app, for the window that `apps/ios` opens. */
fun MainViewController(): UIViewController = AppController()

/** Holds the Compose page and tells the system what stands under the clock: the app has a theme of its own. */
private class AppController : UIViewController(nibName = null, bundle = null) {
    private var clockIsLight = true

    override fun viewDidLoad() {
        super.viewDidLoad()
        val page = ComposeUIViewController {
            val bars = remember { DarkBars() }
            val phoneIsDark = isSystemInDarkTheme()
            var dark by rememberSaveable { mutableStateOf(phoneIsDark) }
            LaunchedEffect(dark, bars.status) { follow(dark, clockIsLight = dark || bars.status) }
            CompositionLocalProvider(LocalDarkBars provides bars) {
                TroupeTheme(dark = dark) { Tour(dark) { dark = it } }
            }
        }
        addChildViewController(page)
        page.view.setFrame(view.bounds)
        page.view.autoresizingMask = UIViewAutoresizingFlexibleWidth or UIViewAutoresizingFlexibleHeight
        view.addSubview(page.view)
        page.didMoveToParentViewController(this)
    }

    /** The keyboard, the selection handles and the menus of the system take the theme from here. */
    private fun follow(dark: Boolean, clockIsLight: Boolean) {
        overrideUserInterfaceStyle = if (dark) UIUserInterfaceStyle.UIUserInterfaceStyleDark else UIUserInterfaceStyle.UIUserInterfaceStyleLight
        this.clockIsLight = clockIsLight
        setNeedsStatusBarAppearanceUpdate()
    }

    override fun preferredStatusBarStyle(): UIStatusBarStyle = if (clockIsLight) UIStatusBarStyleLightContent else UIStatusBarStyleDarkContent
}
