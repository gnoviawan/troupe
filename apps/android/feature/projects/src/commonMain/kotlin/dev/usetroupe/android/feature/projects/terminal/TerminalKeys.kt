package dev.usetroupe.android.feature.projects.terminal

import dev.usetroupe.android.core.terminal.TerminalKey
import kotlin.text.unicode.ExperimentalUnicodeApi
import kotlin.text.unicode.codePointAt

/** The extra-keys row above the keyboard (`e-session`), in its two rows, with the TalkBack labels. */
internal enum class ExtraKey(val label: String) {
    Escape("Escape"),
    Tab("Tab"),
    Ctrl(TerminalLabels.CTRL),
    Alt("Alt"),
    Pipe("Pipe"),
    Tilde("Tilde"),
    Slash("Slash"),
    Paste("Paste"),
    Left("Left arrow"),
    Up("Up arrow"),
    Down("Down arrow"),
    Right("Right arrow"),
    Dash("Dash"),
    ;

    companion object {
        val TopRow: List<ExtraKey> = listOf(Escape, Tab, Ctrl, Alt, Pipe, Tilde, Slash)
        val BottomRow: List<ExtraKey> = listOf(Paste, Left, Up, Down, Right, Dash)
    }
}

/** Ctrl and Alt from the extra-keys row: armed until the next key, then released. */
internal data class StickyModifiers(val ctrl: Boolean = false, val alt: Boolean = false) {
    val any: Boolean get() = ctrl || alt

    companion object {
        val None = StickyModifiers()
    }
}

/** What one key press sends, and the modifiers left armed after it. */
internal data class KeyPress(val events: List<TerminalSessionEvent>, val modifiers: StickyModifiers)

/**
 * Turns extra keys, typed text and hardware keys into session events. Pure, so the encoding is
 * tested without a keyboard. A modifier applies to the next character only, then releases.
 */
internal object TerminalKeys {
    private const val ESC = "\u001b"

    /** An extra key. Ctrl and Alt toggle; Paste sends nothing here (the screen reads the clipboard). */
    fun press(key: ExtraKey, modifiers: StickyModifiers): KeyPress = when (key) {
        ExtraKey.Ctrl -> KeyPress(emptyList(), modifiers.copy(ctrl = !modifiers.ctrl))
        ExtraKey.Alt -> KeyPress(emptyList(), modifiers.copy(alt = !modifiers.alt))
        ExtraKey.Paste -> KeyPress(emptyList(), StickyModifiers.None)
        ExtraKey.Escape -> named(TerminalKey.Escape)
        ExtraKey.Tab -> named(TerminalKey.Tab)
        ExtraKey.Left -> named(TerminalKey.Left)
        ExtraKey.Up -> named(TerminalKey.Up)
        ExtraKey.Down -> named(TerminalKey.Down)
        ExtraKey.Right -> named(TerminalKey.Right)
        ExtraKey.Pipe -> typed("|", modifiers)
        ExtraKey.Tilde -> typed("~", modifiers)
        ExtraKey.Slash -> typed("/", modifiers)
        ExtraKey.Dash -> typed("-", modifiers)
    }

    /**
     * A key with no character (Enter, arrows, Delete). The armed modifiers release without
     * applying: the session's key codes carry no modifier.
     */
    fun named(key: TerminalKey): KeyPress = KeyPress(listOf(TerminalSessionEvent.Key(key)), StickyModifiers.None)

    /**
     * Typed [text] from the IME or a hardware key. The sticky [modifiers], plus Ctrl or Alt held
     * on a hardware keyboard, apply to the first character; a line break is Enter.
     */
    @OptIn(ExperimentalUnicodeApi::class)
    fun typed(
        text: String,
        modifiers: StickyModifiers,
        heldCtrl: Boolean = false,
        heldAlt: Boolean = false,
    ): KeyPress {
        if (text.isEmpty()) return KeyPress(emptyList(), modifiers)
        val ctrl = modifiers.ctrl || heldCtrl
        val alt = modifiers.alt || heldAlt
        val events = ArrayList<TerminalSessionEvent>(2)
        var rest = text
        if (ctrl || alt) {
            val width = text.codePointAt(0).size
            if (width == 1 && text[0] != '\n') {
                events += modified(text[0], ctrl, alt)
                rest = text.substring(1)
            } else if (alt && text[0] != '\n') {
                events += TerminalSessionEvent.Input(ESC + text.substring(0, width))
                rest = text.substring(width)
            }
        }
        appendPlain(rest, events)
        return KeyPress(events, StickyModifiers.None)
    }

    private fun modified(ch: Char, ctrl: Boolean, alt: Boolean): TerminalSessionEvent {
        val control = controlCode(ch)
        return when {
            ctrl && control != null && alt -> TerminalSessionEvent.Input(ESC + control)
            ctrl && control != null -> TerminalSessionEvent.Control(ch)
            alt -> TerminalSessionEvent.Input(ESC + ch)
            else -> TerminalSessionEvent.Input(ch.toString())
        }
    }

    /** The C0 control Ctrl+[ch] names: letters and `@[\]^_`; null for any other character. */
    fun controlCode(ch: Char): Char? {
        val code = ch.uppercaseChar().code
        return if (code in 0x40..0x5f) Char(code - 0x40) else null
    }

    private fun appendPlain(text: String, into: MutableList<TerminalSessionEvent>) {
        var start = 0
        while (start <= text.length) {
            val nl = text.indexOf('\n', start)
            val end = if (nl < 0) text.length else nl
            val segment = text.substring(start, end).replace("\r", "")
            if (segment.isNotEmpty()) into += TerminalSessionEvent.Input(segment)
            if (nl < 0) break
            into += TerminalSessionEvent.Key(TerminalKey.Enter)
            start = nl + 1
        }
    }
}
