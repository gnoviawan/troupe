package dev.usetroupe.android.core.design.sheet

import androidx.compose.runtime.Composable
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties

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
    Dialog(onDismissRequest = onDismiss, properties = whole) { content() }
}
