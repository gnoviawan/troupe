package dev.usetroupe.android.core.design.sheet

import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties

@Composable
actual fun SheetWindow(onDismiss: () -> Unit, content: @Composable () -> Unit) {
    // By itself a dialog of an iPhone keeps clear of the edges and the keyboard, and dims the page.
    val whole = DialogProperties(usePlatformDefaultWidth = false, usePlatformInsets = false, useSoftwareKeyboardInset = false, scrimColor = Color.Transparent)
    Dialog(onDismissRequest = onDismiss, properties = whole) { content() }
}
