package dev.usetroupe.android.core.design

import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import kotlinx.cinterop.useContents
import platform.Foundation.NSNotificationCenter
import platform.Foundation.NSOperationQueue
import platform.Foundation.NSValue
import platform.UIKit.CGRectValue
import platform.UIKit.UIKeyboardFrameEndUserInfoKey
import platform.UIKit.UIKeyboardWillChangeFrameNotification
import platform.UIKit.UIKeyboardWillHideNotification
import platform.UIKit.UIScreen

/** Where the keyboard goes. The phone says it before the keyboard moves, and to the whole app, so one listens for every screen. */
private object Keyboard {
    var height by mutableStateOf(0.dp)
        private set

    init {
        listen(UIKeyboardWillChangeFrameNotification) { height = it }
        listen(UIKeyboardWillHideNotification) { height = 0.dp }
    }

    private fun listen(name: String?, onHeight: (Dp) -> Unit) {
        NSNotificationCenter.defaultCenter.addObserverForName(name, null, NSOperationQueue.mainQueue) { news ->
            val end = news?.userInfo?.get(UIKeyboardFrameEndUserInfoKey) as? NSValue
            val top = end?.CGRectValue()?.useContents { origin.y }
            val screen = UIScreen.mainScreen.bounds.useContents { size.height }
            if (top != null) onHeight((screen - top).coerceAtLeast(0.0).dp)
        }
    }
}

@Composable
actual fun keyboardShown(): Boolean = Keyboard.height > 0.dp

@Composable
actual fun keyboardGoal(): WindowInsets = KeyboardGoal

private object KeyboardGoal : WindowInsets {
    override fun getLeft(density: Density, layoutDirection: LayoutDirection) = 0

    override fun getTop(density: Density) = 0

    override fun getRight(density: Density, layoutDirection: LayoutDirection) = 0

    override fun getBottom(density: Density) = with(density) { Keyboard.height.roundToPx() }
}
