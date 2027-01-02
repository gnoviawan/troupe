package dev.usetroupe.android.feature.chat.transcript.markdown

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import kotlinx.coroutines.delay

/** How long the Copy glyph shows the tick (`chat-markdown-code.tsx:89-90`). */
internal const val COPIED_TICK_MS = 1500L

/**
 * `IconActionButton` (`components/ui/icon-action-button.tsx:48-63`): a [size] wide and [height] high visual slot with a
 * [glyph] icon, `muted-foreground`, pressed `foreground` on `row-hover`; disabled
 * `disabled-foreground`. Compose widens a small pointer target to the 48dp touch minimum by
 * itself, which stands in for the web's 44px `::after` hit ring.
 */
@Composable
internal fun IconAction(
    icon: ImageVector,
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    size: Dp = 24.dp,
    height: Dp = size,
    glyph: Dp = 14.dp,
    tint: androidx.compose.ui.graphics.Color? = null,
) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val color = when {
        !enabled -> colors.disabledForeground
        tint != null -> tint
        pressed -> colors.foreground
        else -> colors.mutedForeground
    }
    Box(
        modifier
            .size(width = size, height = height)
            .clip(TroupeRadii.MdShape)
            .background(if (pressed && enabled) colors.foreground.copy(alpha = 0.06f) else androidx.compose.ui.graphics.Color.Transparent)
            .clickable(interactionSource = interaction, indication = null, enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, contentDescription = null, tint = color, modifier = Modifier.size(glyph))
    }
}

/**
 * A Copy button that swaps to a `text-success` tick for 1.5s (`IconSwap`: in 200ms on the drawer
 * ease, scale .96 -> 1; out 120ms). Reduced motion swaps at once.
 */
@Composable
internal fun CopyAction(
    onCopy: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    size: Dp = 24.dp,
    height: Dp = size,
    glyph: Dp = 14.dp,
    label: String = "Copy",
) {
    var copied by remember { mutableStateOf(false) }
    LaunchedEffect(copied) {
        if (copied) {
            delay(COPIED_TICK_MS)
            copied = false
        }
    }
    val reduced = TroupeTheme.reducedMotion
    val success = TroupeTheme.colors.success
    AnimatedContent(
        targetState = copied,
        transitionSpec = {
            if (reduced) {
                fadeIn(tween(0)) togetherWith fadeOut(tween(0))
            } else {
                (fadeIn(tween(200, easing = TroupeEasing.Drawer)) + scaleIn(tween(200, easing = TroupeEasing.Drawer), initialScale = 0.96f)) togetherWith
                    (fadeOut(tween(120)) + scaleOut(tween(120), targetScale = 0.96f))
            }
        },
        label = "copy-swap",
        modifier = modifier,
    ) { isCopied ->
        IconAction(
            icon = if (isCopied) TroupeIcons.Check else TroupeIcons.Copy,
            label = if (isCopied) "Copied" else label,
            onClick = {
                onCopy()
                copied = true
            },
            enabled = enabled,
            size = size,
            height = height,
            glyph = glyph,
            tint = if (isCopied) success else null,
        )
    }
}
