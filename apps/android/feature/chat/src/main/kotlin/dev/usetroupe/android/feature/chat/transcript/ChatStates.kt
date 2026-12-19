package dev.usetroupe.android.feature.chat.transcript

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.graphics.vector.group
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeTheme

/** The hero question (`chat-start.tsx:100`, `ChatEmptyState.tsx:34`). */
internal fun heroQuestion(hero: EmptyHero): String = when {
    hero.quick -> "What should we do?"
    else -> "What should we do in ${hero.projectName?.ifBlank { null } ?: "this folder"}?"
}

/**
 * `ChatEmptyState` on the phone: the 56dp Troupe mark in `secondary-foreground`, 20dp, then the
 * 22/28 question, centred between the header and the composer with 28dp kept free below.
 */
@Composable
internal fun ChatEmptyState(hero: EmptyHero, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Column(
        modifier.fillMaxSize().padding(start = 20.dp, end = 20.dp, bottom = 28.dp),
        verticalArrangement = Arrangement.spacedBy(20.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        TroupeMark(56.dp, colors.secondaryForeground)
        Text(
            heroQuestion(hero),
            style = TroupeTheme.typography.hero.copy(letterSpacing = (-0.015).em),
            color = colors.foreground,
            textAlign = TextAlign.Center,
            modifier = Modifier.fillMaxWidth().semantics { heading() },
        )
    }
}

/**
 * The full-screen states before a transcript exists (`AgentChatPanel.tsx:100-125,814-856`).
 * Restoring fades in after 150ms over 200ms so a fast load never flashes it.
 */
@Composable
internal fun ChatPhaseScreen(phase: ChatPhase, onEvent: (TranscriptEvent) -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    when (phase) {
        ChatPhase.Ready -> Unit
        ChatPhase.Restoring -> {
            val reduced = TroupeTheme.reducedMotion
            val alpha = remember { Animatable(if (reduced) 1f else 0f) }
            LaunchedEffect(Unit) {
                if (!reduced) {
                    kotlinx.coroutines.delay(150)
                    alpha.animateTo(1f, tween(200))
                }
            }
            val pulse = if (reduced) {
                1f
            } else {
                rememberInfiniteTransition(label = "pulse").animateFloat(
                    initialValue = 1f,
                    targetValue = 0.5f,
                    animationSpec = infiniteRepeatable(tween(1000, easing = LinearEasing), RepeatMode.Reverse),
                    label = "pulse-alpha",
                ).value
            }
            Column(
                modifier
                    .fillMaxSize()
                    .background(colors.background)
                    .graphicsLayer { this.alpha = alpha.value }
                    .semantics { contentDescription = "Restoring chat" },
                verticalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Box(Modifier.size(64.dp).graphicsLayer { this.alpha = pulse }, contentAlignment = Alignment.Center) {
                    TroupeMark(52.dp, colors.foreground)
                }
                Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text("Restoring chat", style = TroupeTheme.typography.row.copy(fontWeight = FontWeight.Medium), color = colors.foreground.copy(alpha = 0.9f))
                    Text("Loading your conversation…", style = TroupeTheme.typography.caption, color = colors.mutedForeground)
                }
            }
        }
        is ChatPhase.RestoreFailed -> PhaseMessage(
            title = "Failed to restore chat.",
            body = phase.message,
            button = "Retry",
            onClick = { onEvent(TranscriptEvent.RetryRestore) },
            modifier = modifier,
        )
        ChatPhase.SessionGone -> PhaseMessage(
            title = "This chat is unavailable.",
            body = "The session no longer exists. Close this tab, or open another chat from history.",
            button = "Close tab",
            onClick = { onEvent(TranscriptEvent.CloseChat) },
            modifier = modifier,
        )
    }
}

@Composable
private fun PhaseMessage(title: String, body: String, button: String, onClick: () -> Unit, modifier: Modifier) {
    val colors = TroupeTheme.colors
    Column(
        modifier.fillMaxSize(),
        verticalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Column(
            Modifier.widthIn(max = 448.dp).padding(horizontal = 24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Text(title, style = TroupeTheme.typography.body, color = colors.foreground, textAlign = TextAlign.Center)
            Text(body, style = TroupeTheme.typography.caption, color = colors.mutedForeground, textAlign = TextAlign.Center)
        }
        TroupeButton(text = button, onClick = onClick, variant = TroupeButtonVariant.Secondary, size = TroupeButtonSize.Sm)
    }
}

/** The Troupe mark (`components/TermulMark.tsx`), drawn in [tint]. */
@Composable
internal fun TroupeMark(size: Dp, tint: Color, modifier: Modifier = Modifier) {
    Icon(TroupeMarkVector, contentDescription = "Troupe", tint = tint, modifier = modifier.size(size))
}

private const val MARK_PATH_A =
    "M272.622,302.62L251.873,302.62C254.474,302.62 256.699,300.753 257.148,298.192L288.639,157.389L248.668,157.389" +
        "L216.975,296.321C216.918,296.642 216.89,296.96 216.89,297.273C216.89,296.96 216.918,296.642 216.975,296.321" +
        "L248.668,157.389L354.887,157.389C358.216,157.389 360.739,160.394 360.163,163.673L353.504,201.53" +
        "C353.053,204.091 350.829,205.959 348.228,205.959L300.845,205.959L277.898,298.192" +
        "C277.448,300.753 275.223,302.62 272.622,302.62Z"

private const val MARK_PATH_B =
    "M146.496,133.765L139.837,171.622C139.261,174.901 141.784,177.907 145.113,177.907L190.062,177.907" +
        "L167.442,268.284C166.865,271.563 169.388,274.568 172.717,274.568L223.11,274.568" +
        "C225.71,274.568 227.935,272.701 228.385,270.14L258.769,135.621C259.346,132.342 256.824,129.337 253.494,129.337" +
        "L151.772,129.337C149.171,129.337 146.947,131.204 146.496,133.765Z"

/** The SVG's 569x507 viewBox with its nested `matrix` groups as translate/scale groups. */
private val TroupeMarkVector: ImageVector by lazy {
    ImageVector.Builder(name = "TroupeMark", defaultWidth = 24.dp, defaultHeight = 24.dp, viewportWidth = 569f, viewportHeight = 569f)
        .apply {
            // Centre the 507-tall artwork in a square viewport.
            group(translationY = 31f) {
                group(translationX = -446.039965f, translationY = -826.589138f) {
                    group(scaleX = 2.924821f, scaleY = 2.924821f, translationX = 37.282287f, translationY = 448.301549f) {
                        group(translationX = -26.278515f) {
                            addPath(
                                pathData = PathParser().parsePathString(MARK_PATH_A).toNodes(),
                                pathFillType = PathFillType.EvenOdd,
                                fill = SolidColor(Color.Black),
                            )
                        }
                        addPath(
                            pathData = PathParser().parsePathString(MARK_PATH_B).toNodes(),
                            pathFillType = PathFillType.EvenOdd,
                            fill = SolidColor(Color.Black),
                        )
                    }
                }
            }
        }
        .build()
}
