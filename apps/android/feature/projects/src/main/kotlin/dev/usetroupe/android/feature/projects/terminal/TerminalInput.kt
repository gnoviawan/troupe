package dev.usetroupe.android.feature.projects.terminal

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
