package dev.usetroupe.android.feature.projects.terminal

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.viewinterop.UIKitView
import dev.usetroupe.android.core.terminal.TerminalKey
import kotlinx.cinterop.CValue
import platform.CoreGraphics.CGRect
import platform.CoreGraphics.CGRectMake
import platform.UIKit.UIKey
import platform.UIKit.UIKeyInputProtocol
import platform.UIKit.UIKeyModifierAlternate
import platform.UIKit.UIKeyModifierControl
import platform.UIKit.UIKeyboardHIDUsage
import platform.UIKit.UIKeyboardHIDUsageKeyboardDeleteForward
import platform.UIKit.UIKeyboardHIDUsageKeyboardDeleteOrBackspace
import platform.UIKit.UIKeyboardHIDUsageKeyboardDownArrow
import platform.UIKit.UIKeyboardHIDUsageKeyboardEnd
import platform.UIKit.UIKeyboardHIDUsageKeyboardEscape
import platform.UIKit.UIKeyboardHIDUsageKeyboardHome
import platform.UIKit.UIKeyboardHIDUsageKeyboardLeftArrow
import platform.UIKit.UIKeyboardHIDUsageKeyboardPageDown
import platform.UIKit.UIKeyboardHIDUsageKeyboardPageUp
import platform.UIKit.UIKeyboardHIDUsageKeyboardReturnOrEnter
import platform.UIKit.UIKeyboardHIDUsageKeyboardRightArrow
import platform.UIKit.UIKeyboardHIDUsageKeyboardTab
import platform.UIKit.UIKeyboardHIDUsageKeyboardUpArrow
import platform.UIKit.UIPress
import platform.UIKit.UIPressesEvent
import platform.UIKit.UITextAutocapitalizationType
import platform.UIKit.UITextAutocorrectionType
import platform.UIKit.UITextSmartDashesType
import platform.UIKit.UITextSmartInsertDeleteType
import platform.UIKit.UITextSmartQuotesType
import platform.UIKit.UITextSpellCheckingType
import platform.UIKit.UIView
import platform.UIKit.accessibilityLabel
import platform.UIKit.isAccessibilityElement

@Composable
internal actual fun TerminalInput(sink: TerminalInputSink, onKeyboard: (TerminalKeyboard?) -> Unit, modifier: Modifier) {
    UIKitView(
        factory = { TerminalInputView(CGRectMake(0.0, 0.0, 1.0, 1.0)).also { onKeyboard(ViewKeyboard(it)) } },
        update = { it.sink = sink },
        onRelease = {
            it.resignFirstResponder()
            it.sink = null
            onKeyboard(null)
        },
        modifier = modifier,
    )
}

/** A Kotlin interface cannot stand on an Objective-C class. */
private class ViewKeyboard(private val view: TerminalInputView) : TerminalKeyboard {
    override fun showKeyboard() {
        view.becomeFirstResponder()
    }

    override fun clearFocus() {
        view.resignFirstResponder()
    }
}

/** Hardware keys that name a terminal key rather than a character. */
private fun terminalKeyFor(code: UIKeyboardHIDUsage): TerminalKey? = when (code) {
    UIKeyboardHIDUsageKeyboardReturnOrEnter -> TerminalKey.Enter
    UIKeyboardHIDUsageKeyboardDeleteOrBackspace -> TerminalKey.Backspace
    UIKeyboardHIDUsageKeyboardDeleteForward -> TerminalKey.Delete
    UIKeyboardHIDUsageKeyboardUpArrow -> TerminalKey.Up
    UIKeyboardHIDUsageKeyboardDownArrow -> TerminalKey.Down
    UIKeyboardHIDUsageKeyboardLeftArrow -> TerminalKey.Left
    UIKeyboardHIDUsageKeyboardRightArrow -> TerminalKey.Right
    UIKeyboardHIDUsageKeyboardTab -> TerminalKey.Tab
    UIKeyboardHIDUsageKeyboardEscape -> TerminalKey.Escape
    UIKeyboardHIDUsageKeyboardHome -> TerminalKey.Home
    UIKeyboardHIDUsageKeyboardEnd -> TerminalKey.End
    UIKeyboardHIDUsageKeyboardPageUp -> TerminalKey.PageUp
    UIKeyboardHIDUsageKeyboardPageDown -> TerminalKey.PageDown
    else -> null
}

/**
 * An invisible view the keyboard types into. What it types comes through [insertText] and
 * [deleteBackward]; the keys of a hardware keyboard that no text says come as presses.
 */
private class TerminalInputView(frame: CValue<CGRect>) : UIView(frame), UIKeyInputProtocol {
    var sink: TerminalInputSink? = null

    init {
        isAccessibilityElement = true
        accessibilityLabel = TerminalLabels.TERMINAL_INPUT
    }

    override fun canBecomeFirstResponder(): Boolean = true

    override fun becomeFirstResponder(): Boolean = super.becomeFirstResponder().also { if (it) sink?.onFocus(true) }

    override fun resignFirstResponder(): Boolean = super.resignFirstResponder().also { if (it) sink?.onFocus(false) }

    override fun hasText(): Boolean = true

    override fun insertText(text: String) {
        if (text == "\n") sink?.onKey(TerminalKey.Enter) else sink?.onText(text, ctrl = false, alt = false)
    }

    override fun deleteBackward() {
        sink?.onKey(TerminalKey.Backspace)
    }

    override fun pressesBegan(presses: Set<*>, withEvent: UIPressesEvent?) {
        val rest = presses.filterNot { press -> (press as? UIPress)?.key?.let(::handle) == true }
        if (rest.isNotEmpty()) super.pressesBegan(rest.toSet(), withEvent)
    }

    /** False for a key whose text comes through [insertText]. */
    private fun handle(key: UIKey): Boolean {
        val out = sink ?: return false
        val named = terminalKeyFor(key.keyCode)
        val ctrl = key.modifierFlags and UIKeyModifierControl != 0L
        val alt = key.modifierFlags and UIKeyModifierAlternate != 0L
        val text = key.charactersIgnoringModifiers
        when {
            named != null -> out.onKey(named)
            (ctrl || alt) && text.isNotEmpty() -> out.onText(text, ctrl, alt)
            else -> return false
        }
        return true
    }

    // A shell takes what was typed, not what the phone makes of it.
    override fun autocorrectionType(): UITextAutocorrectionType = UITextAutocorrectionType.UITextAutocorrectionTypeNo

    override fun autocapitalizationType(): UITextAutocapitalizationType = UITextAutocapitalizationType.UITextAutocapitalizationTypeNone

    override fun spellCheckingType(): UITextSpellCheckingType = UITextSpellCheckingType.UITextSpellCheckingTypeNo

    override fun smartQuotesType(): UITextSmartQuotesType = UITextSmartQuotesType.UITextSmartQuotesTypeNo

    override fun smartDashesType(): UITextSmartDashesType = UITextSmartDashesType.UITextSmartDashesTypeNo

    override fun smartInsertDeleteType(): UITextSmartInsertDeleteType = UITextSmartInsertDeleteType.UITextSmartInsertDeleteTypeNo
}
