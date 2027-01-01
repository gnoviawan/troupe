package dev.usetroupe.android.core.design.sheet

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.uikit.LocalUIViewController
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import dev.usetroupe.android.core.design.TroupeTheme
import platform.UIKit.UIUserInterfaceStyle

@OptIn(ExperimentalComposeUiApi::class)
@Composable
actual fun SheetWindow(onDismiss: () -> Unit, content: @Composable () -> Unit) {
    // By itself a dialog of an iPhone keeps clear of the edges and the keyboard, dims the page, and fades in and out, which
    // showed the page through a sheet that slides.
    val whole = DialogProperties(
        usePlatformDefaultWidth = false,
        usePlatformInsets = false,
        useSoftwareKeyboardInset = false,
        scrimColor = Color.Transparent,
        animateTransition = false,
    )
    Dialog(onDismissRequest = onDismiss, properties = whole) {
        GiveTheme()
        content()
    }
}

/** Compose puts a dialog beside the page and not into it. So the keyboard there would have the phone's theme and not the app's. */
@Composable
private fun GiveTheme() {
    val window = LocalUIViewController.current.view
    val dark = TroupeTheme.colors.isDark
    DisposableEffect(window, dark) {
        window.overrideUserInterfaceStyle = if (dark) UIUserInterfaceStyle.UIUserInterfaceStyleDark else UIUserInterfaceStyle.UIUserInterfaceStyleLight
        onDispose { window.overrideUserInterfaceStyle = UIUserInterfaceStyle.UIUserInterfaceStyleUnspecified }
    }
}
