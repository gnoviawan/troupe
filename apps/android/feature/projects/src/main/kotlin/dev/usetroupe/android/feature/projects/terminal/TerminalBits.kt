package dev.usetroupe.android.feature.projects.terminal

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.ToastMessage
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeToast
import dev.usetroupe.android.core.design.TroupeTypography
import dev.usetroupe.android.feature.projects.shell.ShellText

/** How a status word and its mark are tinted: muted, the live connection blue, or failed red. */
internal enum class StatusTone { Muted, Live, Destructive }

/** A status as the list and the session header say it: one word, a dot or a spinner. */
internal data class StatusLabel(val word: String, val tone: StatusTone, val spinner: Boolean = false)

/** "Exited · code n" for a failure, plain "Exited" for code 0 or an unknown code. */
internal fun exitedWord(code: Int?): String = if (exitFailed(code)) "Exited · code $code" else "Exited"

internal fun exitFailed(code: Int?): Boolean = code != null && code != 0

/** The words of `e-terminals`. */
internal fun TerminalStatusUi.label(): StatusLabel = when (this) {
    TerminalStatusUi.Connecting -> StatusLabel("Connecting", StatusTone.Muted, spinner = true)
    TerminalStatusUi.Closing -> StatusLabel("Closing", StatusTone.Muted, spinner = true)
    TerminalStatusUi.Live -> StatusLabel("Live", StatusTone.Live)
    is TerminalStatusUi.NotOpen -> StatusLabel(if (elsewhere) "Open on another device" else "Not open on this phone", StatusTone.Muted)
    is TerminalStatusUi.Exited ->
        StatusLabel(exitedWord(code), if (exitFailed(code)) StatusTone.Destructive else StatusTone.Muted)
    is TerminalStatusUi.Ended -> StatusLabel("Ended", StatusTone.Destructive)
}

@Composable
private fun toneColor(tone: StatusTone): Color {
    val colors = TroupeTheme.colors
    return when (tone) {
        StatusTone.Muted -> colors.mutedForeground
        StatusTone.Live -> colors.connection
        StatusTone.Destructive -> colors.destructive
    }
}

/** The dot (or muted spinner) before a status word. */
@Composable
internal fun StatusMark(label: StatusLabel, spinnerSize: Dp = 13.dp) {
    val colors = TroupeTheme.colors
    if (label.spinner) {
        TroupeSpinner(size = spinnerSize, tint = colors.mutedForeground)
    } else {
        val dot = if (label.tone == StatusTone.Muted) colors.mutedForeground.copy(alpha = 0.6f) else toneColor(label.tone)
        Box(Modifier.size(6.dp).background(dot, TroupeRadii.Full))
    }
}

/** `.e-st` / `.word`: the mark and the word; the word is red only for a failure. */
@Composable
internal fun StatusWord(label: StatusLabel, modifier: Modifier = Modifier, style: TextStyle = ShellText.meta) {
    Row(modifier, horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
        StatusMark(label)
        Text(
            text = label.word,
            style = style,
            color = if (label.tone == StatusTone.Destructive) TroupeTheme.colors.destructive else TroupeTheme.colors.mutedForeground,
            maxLines = 1,
        )
    }
}

/** The terminal screens' extra text roles, from the mockup's `e-*` rules. */
internal object TerminalText {
    private val base = TroupeTypography.Default
    val keyLabel: TextStyle = base.row.copy(fontSize = 14.sp, lineHeight = 18.sp, fontWeight = FontWeight.Medium)
    val keyMono: TextStyle = base.code.copy(fontSize = 16.sp, lineHeight = 20.sp)
    val chipMono: TextStyle = base.code.copy(fontSize = 13.sp, lineHeight = 18.sp)
    val footMono: TextStyle = base.code.copy(fontSize = 12.sp, lineHeight = 18.sp)
    val boxMono: TextStyle = base.code.copy(fontSize = 12.5.sp, lineHeight = 18.sp)

    /** The last output line in a row, on the row's own second line. */
    val lastLine: TextStyle = base.command
    val intro: TextStyle = base.body.copy(fontSize = 14.sp, lineHeight = 20.sp)
    val panelBody: TextStyle = base.body.copy(fontSize = 15.sp, lineHeight = 22.sp)
    val menuItem: TextStyle = base.row.copy(fontSize = 14.sp, lineHeight = 20.sp, fontWeight = FontWeight.Medium)
    val stepper: TextStyle = base.numeric.copy(fontSize = 13.sp, lineHeight = 18.sp, fontWeight = FontWeight.Medium)
    val whoTitle: TextStyle = base.row.copy(fontSize = 16.sp, lineHeight = 22.sp, fontWeight = FontWeight.SemiBold)
}

/**
 * A pushed screen's app bar (`.ab` with `.ttl`): Back, a title over a muted second line, and an
 * optional trailing action.
 */
@Composable
internal fun TerminalTopBar(
    title: String,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
    statusWord: String? = null,
    trailing: (@Composable () -> Unit)? = null,
    subtitle: @Composable RowScope.() -> Unit,
) {
    val colors = TroupeTheme.colors
    Row(
        modifier.fillMaxWidth().height(56.dp).padding(horizontal = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        TroupeIconButton(icon = TroupeIcons.ArrowLeft, contentDescription = "Back", onClick = onBack, tint = colors.secondaryForeground)
        Column(
            Modifier
                .weight(1f)
                .padding(horizontal = 4.dp)
                .semantics(mergeDescendants = true) {
                    if (statusWord != null) stateDescription = statusWord
                },
        ) {
            Text(
                text = title,
                style = ShellText.barTitle,
                color = colors.foreground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                subtitle()
            }
        }
        trailing?.invoke()
    }
}

/** The muted middle dot between subtitle parts (`opacity: .5`). */
@Composable
internal fun SubtitleDot() {
    Text(text = "·", style = ShellText.meta, color = TroupeTheme.colors.mutedForeground.copy(alpha = 0.5f))
}

/** `.e-lab`: a label over a sheet section. */
@Composable
internal fun SheetLabel(text: String, modifier: Modifier = Modifier) {
    Text(
        text = text,
        style = ShellText.sectionLabel,
        color = TroupeTheme.colors.mutedForeground,
        modifier = modifier.fillMaxWidth().padding(start = 8.dp, end = 8.dp, top = 6.dp),
    )
}

/**
 * `.e-field`: a 48dp single-line field on the `secondary` fill with an edge ring. It owns its text
 * while shown ([value] only seeds it); Done runs [onDone]. [autoFocus] puts the caret at the end.
 */
@Composable
internal fun TerminalTextField(
    value: String,
    onValueChange: (String) -> Unit,
    label: String,
    onDone: () -> Unit,
    modifier: Modifier = Modifier,
    placeholder: String? = null,
    autoFocus: Boolean = false,
) {
    val colors = TroupeTheme.colors
    val style = TroupeTheme.typography.field.copy(color = colors.foreground)
    val shape = RoundedCornerShape(12.dp)
    val focus = remember { FocusRequester() }
    var field by remember { mutableStateOf(TextFieldValue(value, TextRange(value.length))) }
    if (autoFocus) LaunchedEffect(Unit) { focus.requestFocus() }
    Box(
        modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .background(colors.secondary, shape)
            .border(TroupeHairline.Thin, colors.popoverEdge, shape)
            .padding(horizontal = 14.dp),
        contentAlignment = Alignment.CenterStart,
    ) {
        BasicTextField(
            value = field,
            onValueChange = { next ->
                val changed = next.text != field.text
                field = next
                if (changed) onValueChange(next.text)
            },
            singleLine = true,
            textStyle = style,
            cursorBrush = SolidColor(colors.foreground),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { onDone() }),
            modifier = Modifier
                .fillMaxWidth()
                .focusRequester(focus)
                .semantics { contentDescription = label },
            decorationBox = { inner ->
                Box(contentAlignment = Alignment.CenterStart) {
                    if (field.text.isEmpty() && placeholder != null) {
                        Text(placeholder, style = style, color = colors.mutedForeground, maxLines = 1)
                    }
                    inner()
                }
            },
        )
    }
}

/** The notice over the bottom of a pushed page. Undo comes back as [onAction]. */
@Composable
internal fun BoxScope.PageToast(toast: ToastMessage?, onShown: () -> Unit, onAction: () -> Unit = {}, over: Dp = 44.dp) {
    TroupeToast(
        toast = toast,
        onGone = onShown,
        onAction = onAction,
        modifier = Modifier
            .align(Alignment.BottomCenter)
            .windowInsetsPadding(WindowInsets.navigationBars.union(WindowInsets.ime))
            .padding(bottom = over),
    )
}
