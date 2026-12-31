package dev.usetroupe.android.feature.projects.terminal

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import dev.usetroupe.android.core.terminal.TerminalKey

/** Where the terminal's input hands what the user typed; the screen applies the sticky modifiers. */
internal interface TerminalInputSink {
    /** Typed text; [ctrl] and [alt] are held on a hardware keyboard. */
    fun onText(text: String, ctrl: Boolean, alt: Boolean)

    fun onKey(key: TerminalKey)

    fun onFocus(focused: Boolean)
}

/** The keyboard that types into the terminal. */
internal interface TerminalKeyboard {
    /** Takes focus and asks for the soft keyboard. */
    fun showKeyboard()

    /** Ends typing. */
    fun clearFocus()
}

/** The terminal's keyboard target on the screen. [onKeyboard] gets it, and null when it is gone and its keyboard with it. */
@Composable
internal expect fun TerminalInput(sink: TerminalInputSink, onKeyboard: (TerminalKeyboard?) -> Unit, modifier: Modifier = Modifier)
