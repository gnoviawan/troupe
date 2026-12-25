package dev.usetroupe.android.feature.chat.transcript

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.LocalScreenSliding
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.feature.chat.transcript.markdown.CopyAction
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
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
import dev.usetroupe.android.core.design.troupeShadow
import kotlinx.coroutines.flow.first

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
 * Restoring is the history skeleton (v2 `I5`). Failed and Gone are
 * the mockup's `c-chat-error`; the header keeps the chat's title, and the shell reads [ChatPhase]
 * for its "Couldn't open" status word.
 */
@Composable
internal fun ChatPhaseScreen(
    phase: ChatPhase,
    onEvent: (TranscriptEvent) -> Unit,
    modifier: Modifier = Modifier,
    hostName: String? = null,
    newChatDraft: String? = null,
) {
    val colors = TroupeTheme.colors
    when (phase) {
        ChatPhase.Ready -> Unit
        ChatPhase.Restoring -> HistorySkeleton(modifier)
        is ChatPhase.RestoreFailed, ChatPhase.SessionGone -> {
            val copy = chatErrorCopy(phase, hostName, hasDraft = newChatDraft != null) ?: return
            ChatErrorScreen(
                copy = copy,
                onPrimary = {
                    onEvent(if (phase is ChatPhase.RestoreFailed) TranscriptEvent.RetryRestore else TranscriptEvent.CloseChat)
                },
                onSecondary = { onEvent(TranscriptEvent.NewChat(newChatDraft)) },
                onCopyDetails = { onEvent(TranscriptEvent.Copy(it)) },
                modifier = modifier,
            )
        }
    }
}

/** One skeleton bar: [widthFraction] of the row, a user bubble when [bubble] (v2 `.skel`). */
private data class SkeletonBar(val widthFraction: Float, val bubble: Boolean = false, val gapAbove: Dp = 12.dp)

/** v2 `I5`: a prompt, a three-line reply, a second prompt and a two-line reply. */
private val SkeletonBars = listOf(
    SkeletonBar(0.60f, bubble = true, gapAbove = 0.dp),
    SkeletonBar(0.92f),
    SkeletonBar(0.80f),
    SkeletonBar(0.40f),
    SkeletonBar(0.70f, bubble = true, gapAbove = 20.dp),
    SkeletonBar(0.88f),
    SkeletonBar(0.64f),
)

/**
 * The history skeleton (v2 `I5`): bars in the shapes of messages at `foreground` 7%, bottom
 * aligned like a transcript, so the header and the composer stay usable while the chat loads.
 * It fades in 150ms after the page has landed, over 200ms, so a fast load never flashes it, and
 * breathes unless motion is reduced.
 */
@Composable
internal fun HistorySkeleton(modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val reduced = TroupeTheme.reducedMotion
    val alpha = remember { Animatable(if (reduced) 1f else 0f) }
    val sliding = LocalScreenSliding.current
    LaunchedEffect(sliding) {
        if (!reduced) {
            snapshotFlow { sliding.value }.first { !it }
            kotlinx.coroutines.delay(150)
            alpha.animateTo(1f, tween(200))
        }
    }
    // Both animations are read only in the layer block, so a frame redraws the layer and never
    // recomposes the bars while a chat opens.
    val pulse: State<Float>? = if (reduced) {
        null
    } else {
        rememberInfiniteTransition(label = "skeleton").animateFloat(
            initialValue = 1f,
            targetValue = 0.6f,
            animationSpec = infiniteRepeatable(tween(1000, easing = LinearEasing), RepeatMode.Reverse),
            label = "skeleton-alpha",
        )
    }
    val fill = colors.foreground.copy(alpha = 0.07f)
    Column(
        modifier
            .fillMaxSize()
            .background(colors.background)
            .testTag("history-skeleton")
            .graphicsLayer { this.alpha = alpha.value * (pulse?.value ?: 1f) }
            .semantics { contentDescription = "Loading history" }
            .padding(start = 20.dp, end = 16.dp, bottom = 16.dp),
        verticalArrangement = Arrangement.Bottom,
    ) {
        SkeletonBars.forEach { bar ->
            Box(
                Modifier
                    .padding(top = bar.gapAbove)
                    .fillMaxWidth(bar.widthFraction)
                    .align(if (bar.bubble) Alignment.End else Alignment.Start)
                    .height(if (bar.bubble) 40.dp else 14.dp)
                    .background(fill, RoundedCornerShape(if (bar.bubble) 18.dp else 8.dp)),
            )
        }
    }
}

/** v2 `I6`: what the offline chat says; [hostName] blank reads "Your computer". */
internal fun offlineTitle(hostName: String): String = "${hostName.ifBlank { "Your computer" }} is offline"

const val OFFLINE_BODY = "The chat and its history live on that computer. Turn it on or check Troupe Connect."

/** The composer's placeholder under [ChatOfflineState]. */
const val OFFLINE_PLACEHOLDER = "Can't send while offline"

/**
 * The chat's computer is offline (v2 `I6`): centred, a 44dp `card` tile with the monitor glyph,
 * "<computer> is offline", where the chat lives, and Try again. The header and the composer stay
 * in place around it.
 */
@Composable
fun ChatOfflineState(hostName: String, onRetry: () -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Column(
        modifier.fillMaxSize().testTag("chat-offline").padding(horizontal = 32.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(
            Modifier
                .size(44.dp)
                .troupeShadow(TroupeTheme.shadows.control, OfflineTileShape, fill = colors.card),
            contentAlignment = Alignment.Center,
        ) {
            Icon(TroupeIcons.Monitor, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(20.dp))
        }
        Text(
            offlineTitle(hostName),
            style = TroupeTheme.typography.body.copy(fontSize = 17.sp, lineHeight = 24.sp, fontWeight = FontWeight.SemiBold),
            color = colors.foreground,
            textAlign = TextAlign.Center,
            modifier = Modifier.semantics { heading() },
        )
        Text(
            OFFLINE_BODY,
            style = TroupeTheme.typography.body.copy(fontSize = 15.sp, lineHeight = 22.sp),
            color = colors.mutedForeground,
            textAlign = TextAlign.Center,
        )
        TroupeButton(
            text = "Try again",
            onClick = onRetry,
            variant = TroupeButtonVariant.Secondary,
            size = TroupeButtonSize.Touch,
            modifier = Modifier.padding(top = 6.dp),
        )
    }
}

private val OfflineTileShape = RoundedCornerShape(12.dp)

/** What the error screen says for one phase. [details] is the raw error behind "Show details". */
internal data class ChatErrorCopy(
    val title: String,
    val body: String,
    val primary: String,
    val secondary: String,
    val details: String?,
)

/**
 * The copy of the mockup's `c-chat-error`: a failed restore offers Try again, a gone chat Back to
 * chats; both offer a new chat that carries this one's context when there is any to carry.
 */
internal fun chatErrorCopy(phase: ChatPhase, hostName: String?, hasDraft: Boolean): ChatErrorCopy? {
    val computer = hostName?.ifBlank { null } ?: "your computer"
    val secondary = if (hasDraft) "Start a new chat with this context" else "Start a new chat"
    return when (phase) {
        is ChatPhase.RestoreFailed -> ChatErrorCopy(
            title = "This chat couldn't be opened",
            body = "It didn't load from $computer. Your work on $computer is safe.",
            primary = "Try again",
            secondary = secondary,
            details = phase.message.ifBlank { null },
        )
        ChatPhase.SessionGone -> ChatErrorCopy(
            title = "This chat ended on $computer",
            body = "It no longer exists there, so it can't take a message.",
            primary = "Back to chats",
            secondary = secondary,
            details = null,
        )
        ChatPhase.Ready, ChatPhase.Restoring -> null
    }
}

/**
 * Mockup `c-chat-error`: centred, a 52dp `muted` tile with the cloud-off glyph, the 18/24 title,
 * one plain sentence and a "Show details" toggle over the raw error in mono with Copy. The way
 * forward sits low in the thumb zone: the one primary button, then a secondary, both full width.
 */
@Composable
private fun ChatErrorScreen(
    copy: ChatErrorCopy,
    onPrimary: () -> Unit,
    onSecondary: () -> Unit,
    onCopyDetails: (String) -> Unit,
    modifier: Modifier,
) {
    val colors = TroupeTheme.colors
    var detailsOpen by rememberSaveable { mutableStateOf(false) }
    Column(modifier.fillMaxSize().background(colors.terminalBg).navigationBarsPadding()) {
        Column(
            Modifier
                .weight(1f)
                .fillMaxWidth()
                .padding(horizontal = 32.dp),
            verticalArrangement = Arrangement.Center,
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Box(
                Modifier
                    .size(52.dp)
                    .clip(ErrorTileShape)
                    .background(colors.muted)
                    .border(TroupeHairline.Thin, colors.popoverEdge, ErrorTileShape),
                contentAlignment = Alignment.Center,
            ) {
                Icon(TroupeIcons.CloudOff, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(24.dp))
            }
            Spacer(Modifier.height(16.dp))
            Text(
                copy.title,
                style = TroupeTheme.typography.body.copy(fontSize = 18.sp, lineHeight = 24.sp, fontWeight = FontWeight.SemiBold),
                color = colors.foreground,
                textAlign = TextAlign.Center,
                modifier = Modifier.semantics { heading() },
            )
            Spacer(Modifier.height(6.dp))
            Text(
                copy.body,
                style = TroupeTheme.typography.body.copy(lineHeight = 22.sp),
                color = colors.mutedForeground,
                textAlign = TextAlign.Center,
            )
            copy.details?.let { details ->
                Spacer(Modifier.height(10.dp))
                TroupeButton(
                    onClick = { detailsOpen = !detailsOpen },
                    variant = TroupeButtonVariant.Ghost,
                    size = TroupeButtonSize.Touch,
                    modifier = Modifier.semantics { stateDescription = if (detailsOpen) "Expanded" else "Collapsed" },
                ) {
                    Text(if (detailsOpen) "Hide details" else "Show details", style = TroupeTheme.typography.button, color = colors.secondaryForeground)
                    Icon(
                        if (detailsOpen) TroupeIcons.ChevronUp else TroupeIcons.ChevronDown,
                        contentDescription = null,
                        tint = colors.secondaryForeground,
                        modifier = Modifier.size(15.dp),
                    )
                }
                if (detailsOpen) {
                    Spacer(Modifier.height(8.dp))
                    ErrorDetailsBlock(details, onCopy = { onCopyDetails(details) })
                }
            }
        }
        Column(
            Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 30.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            TroupeButton(
                text = copy.primary,
                onClick = onPrimary,
                variant = TroupeButtonVariant.Primary,
                modifier = Modifier.fillMaxWidth().height(48.dp),
            )
            TroupeButton(
                text = copy.secondary,
                onClick = onSecondary,
                variant = TroupeButtonVariant.Secondary,
                modifier = Modifier.fillMaxWidth().height(48.dp),
            )
        }
    }
}

/** The raw error: mono 15/24 in a `muted` well, at most 160dp then it scrolls, Copy at the end. */
@Composable
private fun ErrorDetailsBlock(details: String, onCopy: () -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .clip(TroupeRadii.LgShape)
            .background(colors.muted)
            .padding(start = 12.dp, top = 6.dp, bottom = 6.dp, end = 4.dp),
        verticalAlignment = Alignment.Top,
    ) {
        Text(
            details,
            style = TroupeTheme.typography.code,
            color = colors.mutedForeground,
            modifier = Modifier
                .weight(1f)
                .padding(vertical = 4.dp)
                .heightIn(max = 160.dp)
                .verticalScroll(rememberScrollState()),
        )
        CopyAction(onCopy = onCopy, size = 44.dp, glyph = 16.dp)
    }
}

private val ErrorTileShape = RoundedCornerShape(15.dp)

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
