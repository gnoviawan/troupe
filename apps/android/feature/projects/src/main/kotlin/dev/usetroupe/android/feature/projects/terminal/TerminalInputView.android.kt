package dev.usetroupe.android.feature.projects.terminal

import android.content.Context
import android.graphics.Rect
import android.text.InputType
import android.view.KeyCharacterMap
import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.viewinterop.AndroidView
import dev.usetroupe.android.core.terminal.TerminalKey

/** The terminal's keyboard target on the screen. [onKeyboard] gets it, and null when it is gone and its keyboard with it. */
@Composable
internal fun TerminalInput(sink: TerminalInputSink, onKeyboard: (TerminalKeyboard?) -> Unit, modifier: Modifier = Modifier) {
    val hostView = LocalView.current
    AndroidView(
        factory = { context -> TerminalInputView(context).also(onKeyboard) },
        update = { it.sink = sink },
        onRelease = {
            it.hideKeyboard(hostView)
            it.sink = null
            onKeyboard(null)
        },
        modifier = modifier,
    )
}

/** Hardware and IME key codes that name a terminal key rather than a character. */
internal fun terminalKeyFor(keyCode: Int): TerminalKey? = when (keyCode) {
    KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER -> TerminalKey.Enter
    KeyEvent.KEYCODE_DEL -> TerminalKey.Backspace
    KeyEvent.KEYCODE_FORWARD_DEL -> TerminalKey.Delete
    KeyEvent.KEYCODE_DPAD_UP -> TerminalKey.Up
    KeyEvent.KEYCODE_DPAD_DOWN -> TerminalKey.Down
    KeyEvent.KEYCODE_DPAD_LEFT -> TerminalKey.Left
    KeyEvent.KEYCODE_DPAD_RIGHT -> TerminalKey.Right
    KeyEvent.KEYCODE_TAB -> TerminalKey.Tab
    KeyEvent.KEYCODE_ESCAPE -> TerminalKey.Escape
    KeyEvent.KEYCODE_MOVE_HOME -> TerminalKey.Home
    KeyEvent.KEYCODE_MOVE_END -> TerminalKey.End
    KeyEvent.KEYCODE_PAGE_UP -> TerminalKey.PageUp
    KeyEvent.KEYCODE_PAGE_DOWN -> TerminalKey.PageDown
    else -> null
}

/**
 * The terminal's keyboard target: an invisible view the IME types into. The soft keyboard
 * commits through [TerminalInputConnection]; hardware keys, `adb shell input text` and Maestro's
 * `inputText` arrive as key events in [onKeyDown]. Both paths end in [sink].
 */
private class TerminalInputView(context: Context) : View(context), TerminalKeyboard {
    var sink: TerminalInputSink? = null

    init {
        isFocusable = true
        isFocusableInTouchMode = true
        contentDescription = TerminalLabels.TERMINAL_INPUT
    }

    override fun onCheckIsTextEditor(): Boolean = true

    override fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection {
        outAttrs.inputType = InputType.TYPE_CLASS_TEXT or
            InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD or
            InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        outAttrs.imeOptions = EditorInfo.IME_FLAG_NO_FULLSCREEN or
            EditorInfo.IME_FLAG_NO_EXTRACT_UI or
            EditorInfo.IME_ACTION_NONE
        return TerminalInputConnection(this)
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean =
        handleKey(event) || super.onKeyDown(keyCode, event)

    override fun onFocusChanged(gainFocus: Boolean, direction: Int, previouslyFocusedRect: Rect?) {
        super.onFocusChanged(gainFocus, direction, previouslyFocusedRect)
        sink?.onFocus(gainFocus)
    }

    override fun showKeyboard() {
        requestFocus()
        // The IME serves a view only after it has focus: ask on the next frame.
        post { context.getSystemService(InputMethodManager::class.java)?.showSoftInput(this, InputMethodManager.SHOW_IMPLICIT) }
    }

    /**
     * Hides the soft keyboard through [host]'s window. Compose releases this view after detaching
     * it, and a detached view has no window token, so hiding through its own token does nothing.
     */
    fun hideKeyboard(host: View) {
        context.getSystemService(InputMethodManager::class.java)?.hideSoftInputFromWindow(host.windowToken, 0)
        clearFocus()
    }

    /** A key-down from any source; false when it is not the terminal's (system back, volume). */
    fun handleKey(event: KeyEvent): Boolean {
        val out = sink ?: return false
        terminalKeyFor(event.keyCode)?.let {
            out.onKey(it)
            return true
        }
        val meta = event.metaState and (KeyEvent.META_CTRL_MASK or KeyEvent.META_ALT_MASK).inv()
        val code = event.getUnicodeChar(meta)
        if (code == 0 || (code and KeyCharacterMap.COMBINING_ACCENT) != 0) return false
        out.onText(String(Character.toChars(code)), ctrl = event.isCtrlPressed, alt = event.isAltPressed)
        return true
    }
}

/**
 * The IME's side: commits and finished compositions go to the terminal at once and leave the
 * editable empty; a composition in progress stays here until the IME commits it. A delete with
 * nothing composed is Backspace on the terminal.
 */
private class TerminalInputConnection(private val view: TerminalInputView) : BaseInputConnection(view, true) {
    override fun commitText(text: CharSequence?, newCursorPosition: Int): Boolean {
        super.commitText(text, newCursorPosition)
        flush()
        return true
    }

    override fun finishComposingText(): Boolean {
        super.finishComposingText()
        flush()
        return true
    }

    override fun deleteSurroundingText(beforeLength: Int, afterLength: Int): Boolean {
        if (editable.isNullOrEmpty()) {
            repeat(beforeLength) { view.sink?.onKey(TerminalKey.Backspace) }
            return true
        }
        return super.deleteSurroundingText(beforeLength, afterLength)
    }

    override fun sendKeyEvent(event: KeyEvent): Boolean {
        if (event.action == KeyEvent.ACTION_DOWN && view.handleKey(event)) return true
        if (event.action == KeyEvent.ACTION_UP && terminalKeyFor(event.keyCode) != null) return true
        return super.sendKeyEvent(event)
    }

    private fun flush() {
        val content = editable ?: return
        if (content.isEmpty()) return
        val text = content.toString()
        content.clear()
        view.sink?.onText(text, ctrl = false, alt = false)
    }
}
