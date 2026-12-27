package dev.usetroupe.android.core.design.sheet

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.EnterExitState
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.tween
import androidx.compose.animation.core.updateTransition
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.exclude
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.tappableElement
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.changedToUpIgnoreConsumed
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChangeIgnoreConsumed
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.max
import dev.usetroupe.android.core.design.LocalTextEdge
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineTop
import dev.usetroupe.android.core.design.inertWhile
import dev.usetroupe.android.core.design.troupeShadow
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** Default body padding of a sheet view: `px-3 pt-1` (`ui/mobile-sheet.tsx:132`). */
val SheetBodyPadding = PaddingValues(start = 12.dp, end = 12.dp, top = 4.dp)

/** Shell sheets (Projects, More, row actions): `p-2` with no gap (`mobile/mobile-sheet-rows.ts:35`). */
val ShellSheetBodyPadding = PaddingValues(start = 8.dp, end = 8.dp, top = 8.dp)

private const val SCRIM_ALPHA = 0.8f
private const val SUBVIEW_DIM = 0.35f
private const val SUBVIEW_BENEATH_SHIFT = 0.3f

/**
 * The phone bottom sheet (`MobileSheetContent`, `components/ui/mobile-sheet.tsx`), drawn inside the
 * caller's layout: place it last in a full-screen Box so it covers the screen.
 *
 * - Container: at most 85% of the height, 14dp top corners, a 0.5dp top hairline, `popover` fill and
 *   the `0 -4px 16px #00000066` drop. Opens over 300ms, closes over 200ms, on the drawer ease; a
 *   close half way through the open turns round from there.
 * - A 28dp band holds the 36x5 grab handle (tap closes); the 44dp header is a `44 | 1fr | 44` grid
 *   with Back only on pushed views (root views have no close button).
 * - Handle and header drag the sheet: 4dp slop, 1:1 follow, 0.2x upward rubber band; a release past
 *   min(64dp, 15% of the height) or faster than 0.11 dp/ms dismisses, else it settles back in 200ms.
 * - [path] is the stack of pushed views above the root. A push slides the new view in from the right
 *   while the old one moves 30% left under a 35% dim (300ms); a pop reverses it in 200ms; a pushed
 *   view keeps the root view's height. System back pops one level, then closes.
 * - Keyboard: opening lowers the one the screen left up, which would cover the sheet; a field in the
 *   sheet raises it again and the sheet sits on it.
 * - Three-button navigation: rows stop above the buttons. With gestures they run under the handle.
 * - A sheet the screen left open (the Work sheet, under a pushed sub-agent) is simply there on return.
 * - Reduced motion: every move is instant and views swap with a 150ms fade.
 *
 * @param title the title of the view on top; it cross-fades when it changes
 * @param footer stays under the body, which scrolls above it: the buttons that decide something
 * @param content the body of the view [route] (`null` is the root)
 */
@Composable
fun TroupeMobileSheet(
    visible: Boolean,
    onDismissRequest: () -> Unit,
    title: String,
    modifier: Modifier = Modifier,
    path: List<String> = emptyList(),
    onBack: () -> Unit = {},
    bodyPadding: PaddingValues = SheetBodyPadding,
    bodySpacing: Dp = 8.dp,
    footer: (@Composable () -> Unit)? = null,
    content: @Composable ColumnScope.(route: String?) -> Unit,
) {
    val colors = TroupeTheme.colors
    val shadows = TroupeTheme.shadows
    val reduced = TroupeTheme.reducedMotion
    val density = LocalDensity.current
    val scope = rememberCoroutineScope()
    val dismiss by rememberUpdatedState(onDismissRequest)
    val shown = overlayVisible(visible)
    val focus = LocalFocusManager.current
    val keyboard = LocalSoftwareKeyboardController.current

    var wasOpen by rememberSaveable { mutableStateOf(false) }
    val openness = remember { Animatable(if (shown && (reduced || wasOpen)) 1f else 0f) }
    var rendered by remember { mutableStateOf(shown) }
    var dragPx by remember { mutableFloatStateOf(0f) }
    var heightPx by remember { mutableIntStateOf(0) }
    var settle by remember { mutableStateOf<Job?>(null) }
    var typing by remember { mutableStateOf(false) }
    // Only a keyboard raised from inside the sheet lifts it. One the screen left up is on its way
    // down as the sheet rises, and following it would make the sheet overshoot.
    var keyboardIsOurs by remember { mutableStateOf(false) }

    LaunchedEffect(shown) {
        if (shown) {
            // Runs before a field inside the sheet asks for focus, so that field keeps it.
            focus.clearFocus()
            keyboard?.hide()
            // Asked back while a drag was carrying it out: rise from where it is.
            if (dragPx > 0f && heightPx > 0) openness.snapTo((openness.value - dragPx / heightPx).coerceAtLeast(0f))
            dragPx = 0f
            keyboardIsOurs = typing
            rendered = true
            wasOpen = true
            openness.animateTo(1f, tweenOrSnap(TroupeDurations.SHEET_OPEN, reduced))
        } else {
            wasOpen = false
            if (typing) focus.clearFocus()
            openness.animateTo(0f, tweenOrSnap(TroupeDurations.SHEET_CLOSE, reduced))
            rendered = false
            dragPx = 0f
        }
    }
    ReportClosed(!rendered)

    BackHandler(enabled = shown) {
        if (path.isNotEmpty()) onBack() else onDismissRequest()
    }

    if (!rendered) return
    // Closing: the state behind the sheet often resets as it leaves, so it keeps what it showed.
    val last = remember { LastView() }
    if (shown) {
        last.title = title
        last.path = path
    }

    fun settleTo(targetPx: Float, then: () -> Unit = {}) {
        settle?.cancel()
        if (reduced) {
            dragPx = targetPx
            then()
            return
        }
        settle = scope.launch {
            animate(dragPx, targetPx, animationSpec = tween(TroupeDurations.SHEET_SETTLE, easing = TroupeEasing.Drawer)) { v, _ ->
                dragPx = v
            }
            settle = null
            then()
        }
    }

    val dragArea = Modifier.pointerInput(reduced) {
        awaitEachGesture {
            val down = awaitFirstDown(requireUnconsumed = false)
            // Catching the sheet mid-settle resumes tracking from where it is.
            val caught = settle?.isActive == true
            settle?.cancel()
            settle = null
            val px = density.density
            val baseDp = SheetDrag.rawFor(dragPx / px)
            var totalDp = 0f
            var dragging = caught
            var lastT = down.uptimeMillis
            var velocity = 0f
            var released = false
            var releaseT = down.uptimeMillis
            while (true) {
                val event = awaitPointerEvent()
                val change = event.changes.firstOrNull { it.id == down.id } ?: break
                if (change.changedToUpIgnoreConsumed()) {
                    released = true
                    releaseT = change.uptimeMillis
                    if (dragging) change.consume()
                    break
                }
                if (!change.pressed) break
                val stepDp = change.positionChangeIgnoreConsumed().y / px
                totalDp += stepDp
                if (!dragging) {
                    if (!SheetDrag.passedSlop(totalDp)) continue
                    dragging = true
                }
                val dt = (change.uptimeMillis - lastT).coerceAtLeast(1L)
                velocity = stepDp / dt
                lastT = change.uptimeMillis
                change.consume()
                dragPx = SheetDrag.offsetFor(baseDp + totalDp) * px
            }
            if (!dragging) return@awaitEachGesture
            val dismissed = SheetDrag.shouldDismiss(
                offsetDp = dragPx / px,
                sheetHeightDp = heightPx / px,
                velocityDpPerMs = velocity,
                msSinceLastMove = releaseT - lastT,
                cancelled = !released,
            )
            if (dismissed) settleTo(heightPx.toFloat()) { dismiss() } else settleTo(0f)
        }
    }

    Box(modifier.fillMaxSize().inertWhile(closing = !shown)) {
        // Scrim: `overlay` at 80%, fading with the open progress and the drag.
        Box(
            Modifier
                .fillMaxSize()
                .graphicsLayer {
                    alpha = openness.value * SheetDrag.scrimFactor(dragPx, heightPx.toFloat().coerceAtLeast(1f))
                }
                .background(colors.overlay.copy(alpha = SCRIM_ALPHA))
                .pointerInput(Unit) { detectTapGestures { dismiss() } },
        )
        // The sheet pads the navigation bar itself, so only the keyboard's own height counts here.
        val overKeyboard = if (keyboardIsOurs) Modifier.windowInsetsPadding(WindowInsets.ime.exclude(WindowInsets.navigationBars)) else Modifier
        BoxWithConstraints(Modifier.fillMaxSize().then(overKeyboard)) {
            Column(
                Modifier
                    .align(Alignment.BottomCenter)
                    .fillMaxWidth()
                    .onFocusChanged {
                        typing = it.hasFocus
                        if (it.hasFocus) keyboardIsOurs = true
                    }
                    .heightIn(max = maxHeight * 0.85f)
                    .onSizeChanged { heightPx = it.height }
                    .graphicsLayer {
                        translationY = (1f - openness.value) * size.height + dragPx
                    }
                    .troupeShadow(shadows.mobileSheet, TroupeRadii.SheetShape, fill = colors.popover)
                    .sheetTopHairline(colors.border)
                    .clip(TroupeRadii.SheetShape),
            ) {
                Column(dragArea) {
                    GrabHandle(onClose = { dismiss() })
                    SheetHeader(title = last.title, showBack = last.path.isNotEmpty(), onBack = onBack)
                }
                SheetViews(
                    path = last.path,
                    reduced = reduced,
                    bodyPadding = bodyPadding,
                    bodySpacing = bodySpacing,
                    content = content,
                    modifier = Modifier.weight(1f, fill = false),
                    footed = footer != null,
                )
                if (footer != null) {
                    Box(
                        Modifier
                            .hairlineTop(colors.border)
                            .windowInsetsPadding(WindowInsets.navigationBars)
                            .padding(start = 16.dp, end = 16.dp, top = 10.dp, bottom = 12.dp),
                    ) { footer() }
                }
            }
        }
    }
}

private class LastView {
    var title = ""
    var path = emptyList<String>()
}

private fun tweenOrSnap(durationMs: Int, reduced: Boolean) =
    tween<Float>(if (reduced) 0 else durationMs, easing = TroupeEasing.Drawer)

private fun <T> subviewTween(push: Boolean): FiniteAnimationSpec<T> =
    tween(if (push) TroupeDurations.SHEET_OPEN else TroupeDurations.SHEET_CLOSE, easing = TroupeEasing.Drawer)

/** The 0.5dp `border` top edge, following the 14dp corners. */
private fun Modifier.sheetTopHairline(color: androidx.compose.ui.graphics.Color): Modifier = drawWithContent {
    drawContent()
    val stroke = TroupeHairline.Thin.toPx()
    val r = TroupeRadii.Sheet.toPx()
    val inset = stroke / 2f
    val path = Path().apply {
        moveTo(inset, r)
        arcTo(androidx.compose.ui.geometry.Rect(inset, inset, inset + 2 * r, inset + 2 * r), 180f, 90f, false)
        lineTo(size.width - r, inset)
        arcTo(androidx.compose.ui.geometry.Rect(size.width - inset - 2 * r, inset, size.width - inset, inset + 2 * r), 270f, 90f, false)
    }
    drawPath(path, color, style = Stroke(width = stroke))
}

@Composable
private fun GrabHandle(onClose: () -> Unit) {
    val colors = TroupeTheme.colors
    val shadows = TroupeTheme.shadows
    Box(Modifier.fillMaxWidth().height(28.dp), contentAlignment = Alignment.Center) {
        // A 68dp-wide tap area round the 36x5 bar; Compose widens its height to the 48dp target.
        Box(
            Modifier
                .size(width = 68.dp, height = 28.dp)
                .clickable(interactionSource = null, indication = null, role = Role.Button, onClick = onClose)
                .semantics { contentDescription = "Close" },
            contentAlignment = Alignment.Center,
        ) {
            Box(
                Modifier
                    .size(width = 36.dp, height = 5.dp)
                    .troupeShadow(shadows.control, TroupeRadii.Full, fill = colors.muted),
            )
        }
    }
}

@Composable
private fun SheetHeader(title: String, showBack: Boolean, onBack: () -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier.fillMaxWidth().height(44.dp).padding(horizontal = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(44.dp), contentAlignment = Alignment.Center) {
            if (showBack) {
                TroupeIconButton(
                    icon = TroupeIcons.ArrowLeft,
                    contentDescription = "Back",
                    onClick = onBack,
                    iconSize = 18.dp,
                )
            }
        }
        AnimatedContent(
            targetState = title,
            transitionSpec = {
                fadeIn(tween(TroupeDurations.QUICK)) togetherWith fadeOut(tween(TroupeDurations.QUICK))
            },
            contentAlignment = Alignment.Center,
            modifier = Modifier.weight(1f),
            label = "sheet-title",
        ) { text ->
            Text(
                text = text,
                style = TroupeTheme.typography.sheetTitle,
                color = colors.foreground,
                textAlign = TextAlign.Center,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.fillMaxWidth().semantics { heading() },
            )
        }
        Spacer(Modifier.size(44.dp))
    }
}

@Composable
private fun SheetViews(
    path: List<String>,
    reduced: Boolean,
    bodyPadding: PaddingValues,
    bodySpacing: Dp,
    content: @Composable ColumnScope.(route: String?) -> Unit,
    modifier: Modifier = Modifier,
    footed: Boolean = false,
) {
    val colors = TroupeTheme.colors
    val density = LocalDensity.current
    // A footer keeps clear of the navigation bar itself.
    val navBottom = if (footed) 0.dp else WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    // Zero with gesture navigation, the bar's height with buttons.
    val buttons = if (footed) 0.dp else WindowInsets.tappableElement.asPaddingValues().calculateBottomPadding()
    val bottomPadding = max(12.dp, navBottom - buttons)
    var rootHeightPx by remember { mutableIntStateOf(0) }
    val pathTransition = updateTransition(targetState = path, label = "sheet-views")
    pathTransition.AnimatedContent(
        modifier = modifier.padding(bottom = buttons),
        transitionSpec = {
            val push = targetState.size >= initialState.size
            val slide = subviewTween<IntOffset>(push)
            val transform = when {
                reduced -> fadeIn(tween(TroupeDurations.QUICK)) togetherWith fadeOut(tween(TroupeDurations.QUICK))
                push -> slideInHorizontally(slide) { it } togetherWith
                    slideOutHorizontally(slide) { -(it * SUBVIEW_BENEATH_SHIFT).toInt() }
                else -> slideInHorizontally(slide) { -(it * SUBVIEW_BENEATH_SHIFT).toInt() } togetherWith
                    slideOutHorizontally(slide) { it }
            }
            // The deeper view is always on top: it slides in over the root, and out over it.
            transform.targetContentZIndex = targetState.size.toFloat()
            transform.using(SizeTransform(clip = true) { _, _ -> subviewTween(push) })
        },
        contentKey = { it.joinToString("\n") },
    ) { viewPath ->
        val popping = pathTransition.targetState.size < pathTransition.currentState.size
        val dim by transition.animateFloat(
            transitionSpec = { subviewTween(push = !popping) },
            label = "subview-dim",
        ) { state ->
            when {
                reduced -> 0f
                state == EnterExitState.PreEnter && popping -> SUBVIEW_DIM
                state == EnterExitState.PostExit && !popping -> SUBVIEW_DIM
                else -> 0f
            }
        }
        val minHeight = if (viewPath.isEmpty() || rootHeightPx == 0) 0.dp else with(density) { rootHeightPx.toDp() }
        Box(
            Modifier
                .fillMaxWidth()
                .heightIn(min = minHeight)
                .background(colors.popover)
                .then(if (viewPath.isEmpty()) Modifier.onSizeChanged { rootHeightPx = it.height } else Modifier)
                .drawWithContent {
                    drawContent()
                    if (dim > 0f) drawRect(colors.overlay.copy(alpha = dim))
                },
        ) {
            Column(
                Modifier
                    .fillMaxWidth()
                    .verticalScroll(rememberScrollState())
                    .padding(bodyPadding)
                    .padding(bottom = bottomPadding),
                verticalArrangement = Arrangement.spacedBy(bodySpacing),
            ) {
                OverlayContent {
                    CompositionLocalProvider(LocalTextEdge provides TroupeLayout.SheetInset) { content(viewPath.lastOrNull()) }
                }
            }
        }
    }
}
