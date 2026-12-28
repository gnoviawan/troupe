package dev.usetroupe.android.core.design.sheet

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.LocalTextEdge
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.blockTouches

/**
 * The one way the app asks before something that cannot be undone: a bottom sheet with a question that
 * names the thing ("Delete notes.md?"), what goes and what stays, the button and Cancel. The question
 * wraps, so a long name is read whole. The buttons take no tap until the sheet is up: the second tap of a
 * double tap must not answer.
 *
 * @param destructive the red button
 * @param other a third way out, between the two ("Discard")
 * @param body more than words, under [message]
 */
@Composable
fun ConfirmSheet(
    visible: Boolean,
    onDismissRequest: () -> Unit,
    question: String,
    confirmLabel: String,
    onConfirm: () -> Unit,
    modifier: Modifier = Modifier,
    message: String? = null,
    destructive: Boolean = false,
    enabled: Boolean = true,
    other: (@Composable () -> Unit)? = null,
    body: (@Composable ColumnScope.() -> Unit)? = null,
) {
    TroupeMobileSheet(
        visible = visible,
        onDismissRequest = onDismissRequest,
        title = "",
        modifier = modifier.semantics { paneTitle = question },
        bodyPadding = PaddingValues(bottom = 6.dp),
        bodySpacing = 0.dp,
        footer = {
            val reduced = TroupeTheme.reducedMotion
            val up = remember { Animatable(if (reduced) 1f else 0f) }
            LaunchedEffect(Unit) { up.animateTo(1f, tween(TroupeDurations.SHEET_OPEN)) }
            Box(Modifier.blockTouches(Unit) { up.value < 1f }) {
                ButtonRow(equal = true) {
                    TroupeButton(
                        text = confirmLabel,
                        onClick = onConfirm,
                        variant = if (destructive) TroupeButtonVariant.Destructive else TroupeButtonVariant.Primary,
                        size = TroupeButtonSize.Phone,
                        enabled = enabled,
                    )
                    other?.invoke()
                    TroupeButton("Cancel", onDismissRequest, variant = TroupeButtonVariant.Secondary, size = TroupeButtonSize.Phone)
                }
            }
        },
    ) {
        Text(
            question,
            style = TroupeTheme.typography.sheetHeading,
            color = TroupeTheme.colors.foreground,
            modifier = Modifier.fillMaxWidth().padding(horizontal = LocalTextEdge.current, vertical = 4.dp).semantics { heading() },
        )
        if (message != null) RowNote(message)
        body?.invoke(this)
    }
}
