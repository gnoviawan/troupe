package dev.usetroupe.android.core.design

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.core.rememberTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.sheet.OverlayContent
import dev.usetroupe.android.core.design.sheet.OverPage
import dev.usetroupe.android.core.design.sheet.coversPage
import dev.usetroupe.android.core.design.sheet.overlayVisible

/**
 * A phone confirm modal (`ui/dialog.tsx` with `phone-modal-classes.ts`): an `overlay` scrim at 90%,
 * a `card` with a 1dp `border`, 16dp radius, 24dp padding and `shadow-lg`, 16dp side gutters inside
 * the safe areas, a body that scrolls when the card hits its max height, and a footer whose buttons
 * stack full width at 44dp with the confirm on top. Fades and zooms in over 200ms, out over 140ms.
 * Drawn over the whole page, like [dev.usetroupe.android.core.design.sheet.TroupeMobileSheet].
 */
@Composable
fun TroupePhoneModal(
    visible: Boolean,
    onDismissRequest: () -> Unit,
    title: String,
    confirmLabel: String,
    onConfirm: () -> Unit,
    modifier: Modifier = Modifier,
    message: String? = null,
    dismissLabel: String = "Cancel",
    destructive: Boolean = false,
    body: (@Composable ColumnScope.() -> Unit)? = null,
) {
    OverPage(overlayVisible(visible)) { shown, onClosed ->
        OpenModal(shown, onClosed, onDismissRequest, title, confirmLabel, onConfirm, modifier, message, dismissLabel, destructive, body)
    }
}

/** The modal from its first frame until its close has played, which it tells with [onClosed]. */
@Composable
private fun OpenModal(
    shown: Boolean,
    onClosed: () -> Unit,
    onDismissRequest: () -> Unit,
    title: String,
    confirmLabel: String,
    onConfirm: () -> Unit,
    modifier: Modifier,
    message: String?,
    dismissLabel: String,
    destructive: Boolean,
    body: (@Composable ColumnScope.() -> Unit)?,
) {
    val colors = TroupeTheme.colors
    val shadows = TroupeTheme.shadows
    val type = TroupeTheme.typography
    val reduced = TroupeTheme.reducedMotion
    val dismiss by rememberUpdatedState(onDismissRequest)
    BackHandler(enabled = shown) { dismiss() }

    // Starts hidden, so a modal composed already visible still plays its entrance.
    val state = remember { MutableTransitionState(false) }
    state.targetState = shown
    val transition = rememberTransition(state, label = "modal")
    val closed = !state.currentState && !state.targetState
    LaunchedEffect(closed) { if (closed) onClosed() }
    DarkenBars(up = shown, navigation = true)

    val enterMs = if (reduced) 0 else TroupeDurations.DIALOG_IN
    val exitMs = if (reduced) 0 else TroupeDurations.DIALOG_OUT
    if (closed) return
    // The second tap of a double tap must not answer a question that opens under the finger.
    Box(modifier.fillMaxSize().then(if (shown) Modifier.coversPage(title) else Modifier.inertWhile(closing = true)).blockTouches(Unit) { !state.currentState }) {
        transition.AnimatedVisibility(
            visible = { it },
            enter = fadeIn(tween(enterMs, easing = TroupeEasing.Out)),
            exit = fadeOut(tween(exitMs, easing = TroupeEasing.Out)),
        ) {
            Box(
                Modifier
                    .fillMaxSize()
                    .background(colors.overlay.copy(alpha = 0.9f))
                    .pointerInput(Unit) { detectTapGestures { dismiss() } },
            )
        }
        transition.AnimatedVisibility(
            visible = { it },
            enter = fadeIn(tween(enterMs, easing = TroupeEasing.Out)) +
                scaleIn(tween(enterMs, easing = TroupeEasing.Out), initialScale = 0.95f),
            exit = fadeOut(tween(exitMs, easing = TroupeEasing.Out)) +
                scaleOut(tween(exitMs, easing = TroupeEasing.Out), targetScale = 0.95f),
            modifier = Modifier
                .align(Alignment.Center)
                .windowInsetsPadding(WindowInsets.safeDrawing)
                .padding(16.dp),
        ) {
            Column(
                Modifier
                    .widthIn(max = 512.dp)
                    .fillMaxWidth()
                    .troupeShadow(shadows.lg, TroupeRadii.XxlShape, fill = colors.card)
                    .border(TroupeHairline.Regular, colors.border, TroupeRadii.XxlShape)
                    .clip(TroupeRadii.XxlShape)
                    // Taps on the card stay on the card.
                    .pointerInput(Unit) { detectTapGestures { } }
                    .padding(24.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                Column(
                    Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Text(title, style = type.dialogTitle, color = colors.foreground, modifier = Modifier.semantics { heading() })
                    if (message != null) Text(message, style = type.body, color = colors.mutedForeground)
                    if (body != null) OverlayContent { body() }
                }
                // `flex-col-reverse`: the confirm (last in the DOM) sits on top.
                Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    TroupeButton(
                        text = confirmLabel,
                        onClick = onConfirm,
                        variant = if (destructive) TroupeButtonVariant.Destructive else TroupeButtonVariant.Primary,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    TroupeButton(
                        text = dismissLabel,
                        onClick = { dismiss() },
                        variant = TroupeButtonVariant.Secondary,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            }
        }
    }
}
