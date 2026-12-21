package dev.usetroupe.android.feature.projects.terminal

import dev.usetroupe.android.core.terminal.TerminalKey
import dev.usetroupe.android.feature.projects.terminal.TerminalSessionEvent.Control
import dev.usetroupe.android.feature.projects.terminal.TerminalSessionEvent.Input
import dev.usetroupe.android.feature.projects.terminal.TerminalSessionEvent.Key
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** What the extra keys, the soft keyboard and a hardware keyboard send to the terminal. */
class TerminalKeysTest {
    private val none = StickyModifiers.None
    private val ctrl = StickyModifiers(ctrl = true)
    private val alt = StickyModifiers(alt = true)
    private val both = StickyModifiers(ctrl = true, alt = true)

    @Test
    fun ctrlThenALetterSendsItsControlAndReleases() {
        val press = TerminalKeys.typed("c", ctrl)
        assertEquals(listOf(Control('c')), press.events)
        assertEquals(none, press.modifiers)
    }

    @Test
    fun ctrlNamesTheControlsOfAtAndTheBrackets() {
        "@[\\]^_".forEach { ch -> assertEquals("Ctrl+$ch", listOf(Control(ch)), TerminalKeys.typed(ch.toString(), ctrl).events) }
    }

    @Test
    fun ctrlOnAnyOtherCharacterSendsItUnchanged() {
        assertEquals(listOf(Input("1")), TerminalKeys.typed("1", ctrl).events)
        assertEquals(listOf(Input("/")), TerminalKeys.press(ExtraKey.Slash, ctrl).events)
    }

    @Test
    fun altPrefixesEscape() {
        assertEquals(listOf(Input("\u001bx")), TerminalKeys.typed("x", alt).events)
        assertEquals(listOf(Input("\u001b|")), TerminalKeys.press(ExtraKey.Pipe, alt).events)
    }

    @Test
    fun ctrlAndAltTogetherSendEscapeThenTheControl() {
        assertEquals(listOf(Input("\u001b\u0003")), TerminalKeys.typed("c", both).events)
        assertEquals("no control for a digit: Alt alone applies", listOf(Input("\u001b1")), TerminalKeys.typed("1", both).events)
    }

    @Test
    fun modifiersApplyToTheFirstCharacterOnly() {
        val press = TerminalKeys.typed("cd", ctrl)
        assertEquals(listOf(Control('c'), Input("d")), press.events)
        assertEquals(none, press.modifiers)
    }

    @Test
    fun aLineBreakIsEnter() {
        assertEquals(listOf(Input("ls"), Key(TerminalKey.Enter)), TerminalKeys.typed("ls\n", none).events)
        assertEquals(listOf(Key(TerminalKey.Enter)), TerminalKeys.typed("\r\n", none).events)
        assertEquals("Ctrl does not turn Enter into a control", listOf(Key(TerminalKey.Enter)), TerminalKeys.typed("\n", ctrl).events)
    }

    @Test
    fun heldHardwareModifiersCountLikeStickyOnes() {
        assertEquals(listOf(Control('z')), TerminalKeys.typed("z", none, heldCtrl = true).events)
        assertEquals(listOf(Input("\u001bb")), TerminalKeys.typed("b", none, heldAlt = true).events)
    }

    @Test
    fun ctrlAndAltToggleWithoutSending() {
        val armed = TerminalKeys.press(ExtraKey.Ctrl, none)
        assertEquals(emptyList<TerminalSessionEvent>(), armed.events)
        assertEquals(ctrl, armed.modifiers)
        assertEquals(none, TerminalKeys.press(ExtraKey.Ctrl, armed.modifiers).modifiers)
        assertEquals(both, TerminalKeys.press(ExtraKey.Alt, ctrl).modifiers)
    }

    @Test
    fun namedKeysSendTheirCodeAndReleaseTheModifiers() {
        val cases = mapOf(
            ExtraKey.Escape to TerminalKey.Escape,
            ExtraKey.Tab to TerminalKey.Tab,
            ExtraKey.Left to TerminalKey.Left,
            ExtraKey.Up to TerminalKey.Up,
            ExtraKey.Down to TerminalKey.Down,
            ExtraKey.Right to TerminalKey.Right,
        )
        cases.forEach { (extra, key) ->
            val press = TerminalKeys.press(extra, both)
            assertEquals(extra.label, listOf(Key(key)), press.events)
            assertEquals(none, press.modifiers)
        }
        assertEquals(listOf(Key(TerminalKey.Backspace)), TerminalKeys.named(TerminalKey.Backspace).events)
    }

    @Test
    fun symbolKeysTypeTheirCharacter() {
        assertEquals(listOf(Input("|")), TerminalKeys.press(ExtraKey.Pipe, none).events)
        assertEquals(listOf(Input("~")), TerminalKeys.press(ExtraKey.Tilde, none).events)
        assertEquals(listOf(Input("/")), TerminalKeys.press(ExtraKey.Slash, none).events)
        assertEquals(listOf(Input("-")), TerminalKeys.press(ExtraKey.Dash, none).events)
    }

    @Test
    fun pasteSendsNothingHereAndReleases() {
        val press = TerminalKeys.press(ExtraKey.Paste, ctrl)
        assertEquals(emptyList<TerminalSessionEvent>(), press.events)
        assertEquals(none, press.modifiers)
    }

    @Test
    fun emptyTextKeepsTheArmedModifiers() {
        assertEquals(ctrl, TerminalKeys.typed("", ctrl).modifiers)
    }

    @Test
    fun aCharacterOutsideTheBasicPlaneStaysWhole() {
        assertEquals(listOf(Input("\u001b😀")), TerminalKeys.typed("😀", alt).events)
        assertEquals(listOf(Input("😀")), TerminalKeys.typed("😀", ctrl).events)
    }

    @Test
    fun controlCodes() {
        assertEquals('\u0001', TerminalKeys.controlCode('a'))
        assertEquals('\u0001', TerminalKeys.controlCode('A'))
        assertEquals('\u0000', TerminalKeys.controlCode('@'))
        assertEquals('\u001f', TerminalKeys.controlCode('_'))
        assertNull(TerminalKeys.controlCode('?'))
        assertNull(TerminalKeys.controlCode('1'))
    }

    @Test
    fun theRowsHoldEveryKeyWithItsTalkBackLabel() {
        assertEquals(
            listOf("Escape", "Tab", "Ctrl", "Alt", "Pipe", "Tilde", "Slash"),
            ExtraKey.TopRow.map { it.label },
        )
        assertEquals(
            listOf("Paste", "Left arrow", "Up arrow", "Down arrow", "Right arrow", "Dash"),
            ExtraKey.BottomRow.map { it.label },
        )
    }
}
