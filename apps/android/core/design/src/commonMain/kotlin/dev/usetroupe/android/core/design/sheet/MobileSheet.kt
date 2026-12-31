package dev.usetroupe.android.core.design.sheet

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.EnterExitState
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.core.Animatable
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
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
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
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.max
import dev.usetroupe.android.core.design.DarkenBars
import dev.usetroupe.android.core.design.HeaderAction
import dev.usetroupe.android.core.design.NameLine
import dev.usetroupe.android.core.design.SystemBackHandler
import dev.usetroupe.android.core.design.TouchWatch
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.inertWhile
import dev.usetroupe.android.core.design.mirrorInRtl
import dev.usetroupe.android.core.design.troupeShadow

/** Default body padding of a sheet view: `px-3 pt-1` (`ui/mobile-sheet.tsx:132`). */
val SheetBodyPadding = PaddingValues(start = 12.dp, end = 12.dp, top = 4.dp)

/** Shell sheets (Projects, More, row actions): `p-2` with no gap (`mobile/mobile-sheet-rows.ts:35`). */
val ShellSheetBodyPadding = PaddingValues(start = 8.dp, end = 8.dp, top = 8.dp)

private const val SCRIM_ALPHA = 0.8f
private const val SUBVIEW_DIM = 0.35f
private const val SUBVIEW_BENEATH_SHIFT = 0.3f

/**
 * The phone bottom sheet. It is drawn over the whole page by the [SheetLayer] round it, wherever it is
 * called. Without one it is drawn in place: put it last in a full-screen Box.
 *
 * - As tall as its content, at most 90% of the screen; a view that is [tall] keeps its [tallHeight]: a
 *   list that comes late or gets shorter while it is searched, or something to read.
 *   26dp top corners, `popover`. Opens in 300ms, closes in 200ms, on the drawer curve.
 * - A grab handle (a tap closes), then the title at the 24dp text edge with [actions] at its end, and
 *   Back in front of it on a pushed view. An empty [title] leaves the header out.
 * - It follows the finger 1:1 when pulled by the handle, the header or a body that is at its top, and
 *   resists upward. A drag that scrolled the body first leaves the sheet alone until the finger is up.
 *   Let go past 64dp, 15% of its height or with a flick and it goes on at the finger's speed
 *   ([SheetDrag]); else it comes back. It can be caught until it is out, and only then calls
 *   [onDismissRequest]. An owner that keeps [visible] true gets it back too.
 * - [path] is the stack of pushed views above the root. A push brings the new view in from the right
 *   while the old one goes 30% left under a 35% dim (300ms), and the height of the sheet moves along; a
 *   pop is the reverse in 200ms. System back pops one level, then closes.
 * - Every move can be turned round halfway and goes on from where it is.
 * - Keyboard: opening lowers the one the screen left up, which would cover the sheet; a field in the
 *   sheet raises it again and the sheet sits on it.
 * - Three-button navigation: rows stop above the buttons. With gestures they run under the handle
 *   and fade out over it while there is more; the last one stops above it.
 * - A sheet the screen left open (the Work sheet, under a pushed sub-agent) is simply there on return.
 * - Reduced motion: every move is instant and the sheet still follows the finger.
 *
 * @param title the title of the view on top; it cross-fades when it changes
 * @param bodyPadding zero for rows that fill edge to edge: they bring their own 24dp ([LocalTextEdge])
 * @param tall whether the view [route] has [tallHeight] whatever is in it, so nothing in it can change its height
 * @param pinned stays on the screen between the title and the part that scrolls
 * @param footer stays on the screen under the part that scrolls: the
 *   buttons that decide something. Use a `ButtonRow`. It keeps clear of the navigation bar
 * @param content the body of the view [route] (`null` is the root); it scrolls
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
    tall: (route: String?) -> Boolean = { false },
    tallHeight: SheetHeight = SheetHeight.Frame(),
    actions: @Composable RowScope.() -> Unit = {},
    pinned: (@Composable (route: String?) -> Unit)? = null,
    footer: (@Composable (route: String?) -> Unit)? = null,
    content: @Composable ColumnScope.(route: String?) -> Unit,
) {
    val wanted = overlayVisible(visible)
    // Kept here and not in the sheet, so one that is not there on return forgets it.
    val wasOpen = rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(wanted) { if (!wanted) wasOpen.value = false }
    OverPage(wanted) { shown, onClosed ->
        OpenSheet(shown, wasOpen, onClosed, onDismissRequest, title, modifier, path, onBack, bodyPadding, bodySpacing, tall, actions, pinned, footer, content, tallHeight = tallHeight)
    }
}

/** The sheet from its first frame until its close has played, which it tells with [onClosed]. */
@Composable
internal fun OpenSheet(
    shown: Boolean,
    wasOpen: MutableState<Boolean>,
    onClosed: () -> Unit,
    onDismissRequest: () -> Unit,
    title: String,
    modifier: Modifier,
    path: List<String>,
    onBack: () -> Unit,
    bodyPadding: PaddingValues,
    bodySpacing: Dp,
    tall: (route: String?) -> Boolean,
    actions: @Composable RowScope.() -> Unit,
    pinned: (@Composable (route: String?) -> Unit)?,
    footer: (@Composable (route: String?) -> Unit)?,
    content: @Composable ColumnScope.(route: String?) -> Unit,
    /** Takes the place of the views, and says how tall the sheet is. */
    frame: SheetFrame? = null,
    tallHeight: SheetHeight = SheetHeight.Frame(),
) {
    val colors = TroupeTheme.colors
    val shadows = TroupeTheme.shadows
    val motion = TroupeTheme.motion
    val reduced = motion.reduced
    val scope = rememberCoroutineScope()
    val dismiss by rememberUpdatedState(onDismissRequest)
    val closed by rememberUpdatedState(onClosed)
    val focus = LocalFocusManager.current
    val keyboard = LocalSoftwareKeyboardController.current

    val openness = remember { Animatable(if (shown && (reduced || wasOpen.value)) 1f else 0f) }
    val drag = remember { SheetPull(scope) }
    drag.density = LocalDensity.current.density
    drag.motion = motion
    drag.shown = shown
    drag.onDismiss = { dismiss() }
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
            val pulled = drag.take()
            if (pulled > 0f) openness.snapTo((openness.value - pulled / drag.heightPx).coerceAtLeast(0f))
            keyboardIsOurs = typing
            wasOpen.value = true
            openness.animateTo(1f, motion.sheet(opening = true))
        } else {
            if (typing) focus.clearFocus()
            if (drag.out) openness.snapTo(0f) else openness.animateTo(0f, motion.sheet(opening = false))
            drag.take()
            closed()
        }
    }
    DarkenBars(up = shown, navigation = false)
    val scrim = remember { { openness.value * SheetDrag.scrimFactor(drag.offsetPx, drag.heightPx.coerceAtLeast(1f)) } }
    LocalPageScrims.current.Count(remember { { scrim() * SCRIM_ALPHA } })

    SystemBackHandler(enabled = shown) {
        if (path.isNotEmpty()) onBack() else onDismissRequest()
    }

    // Closing: the state behind the sheet often resets as it leaves, so it keeps what it showed.
    val last = remember { LastView() }
    if (shown) {
        last.title = title
        last.path = path
    }
    LaunchedEffect(last.path) { drag.pageChanged() }

    BoxWithConstraints(modifier.fillMaxSize().then(if (shown) Modifier.coversPage(title) else Modifier.inertWhile(closing = true))) {
        val screen = maxHeight
        // Scrim: `overlay` at 80%, fading with the open progress and the drag.
        Box(
            Modifier
                .fillMaxSize()
                .graphicsLayer { alpha = scrim() }
                .background(colors.overlay.copy(alpha = SCRIM_ALPHA))
                .pointerInput(Unit) { detectTapGestures { dismiss() } },
        )
        // The sheet pads the navigation bar itself, so only the keyboard's own height counts here.
        val overKeyboard = if (keyboardIsOurs) Modifier.windowInsetsPadding(WindowInsets.ime.exclude(WindowInsets.navigationBars)) else Modifier
        BoxWithConstraints(Modifier.fillMaxSize().then(overKeyboard)) {
            val most = maxHeight * MAX_HEIGHT
            val spare = most - sheetFrameHeight(room = maxHeight, screen = screen)
            val tallness = if (frame == null) Modifier.heightIn(max = most) else Modifier.height(frame.height(maxHeight, screen))
            Column(
                Modifier
                    .align(Alignment.BottomCenter)
                    .fillMaxWidth()
                    .onFocusChanged {
                        typing = it.hasFocus
                        if (it.hasFocus) keyboardIsOurs = true
                    }
                    .then(tallness)
                    .onSizeChanged { drag.heightPx = it.height.toFloat() }
                    .graphicsLayer {
                        translationY = (1f - openness.value) * size.height + drag.offsetPx
                    }
                    .tail(colors.popover)
                    .troupeShadow(shadows.mobileSheet, TroupeRadii.SheetShape, fill = colors.popover)
                    .sheetTopHairline(colors.border)
                    .clip(TroupeRadii.SheetShape),
            ) {
                Column(Modifier.pullToClose(drag)) {
                    GrabHandle(onClose = { dismiss() })
                    if (last.title.isNotEmpty() || last.path.isNotEmpty()) {
                        SheetHeader(title = last.title, showBack = last.path.isNotEmpty(), onBack = onBack, actions = actions)
                    }
                }
                val pulls = Modifier.watchBody(drag).nestedScroll(drag)
                if (frame != null) {
                    FrameBody(frame, drag.touch, Modifier.weight(1f).then(pulls))
                } else {
                    SheetViews(
                        path = last.path,
                        bodyPadding = bodyPadding,
                        bodySpacing = bodySpacing,
                        tall = tall,
                        tallHeight = tallHeight,
                        spare = spare,
                        pinned = pinned,
                        footer = footer,
                        touch = drag.touch,
                        content = content,
                        modifier = Modifier.weight(1f, fill = false).then(pulls),
                    )
                }
            }
        }
    }
}

/** The height of the three buttons under a sheet, zero with gesture navigation; and what its last row keeps free above that. */
@Composable
internal fun sheetBottom(): Pair<Dp, Dp> {
    val bar = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val buttons = WindowInsets.tappableElement.asPaddingValues().calculateBottomPadding()
    return buttons to max(12.dp, bar - buttons)
}

/** Fills the gap under a sheet that is pulled up past its rest place. */
private fun Modifier.tail(color: Color): Modifier = drawBehind {
    drawRect(color, topLeft = Offset(0f, size.height - 1f), size = Size(size.width, size.height))
}

private class LastView {
    var title = ""
    var path = emptyList<String>()
}

/** The 0.5dp `border` top edge, following the corners. */
private fun Modifier.sheetTopHairline(color: Color): Modifier = drawWithContent {
    drawContent()
    val stroke = TroupeHairline.Thin.toPx()
    val r = TroupeRadii.Sheet.toPx()
    val inset = stroke / 2f
    val path = Path().apply {
        moveTo(inset, r)
        arcTo(Rect(inset, inset, inset + 2 * r, inset + 2 * r), 180f, 90f, false)
        lineTo(size.width - r, inset)
        arcTo(Rect(size.width - inset - 2 * r, inset, size.width - inset, inset + 2 * r), 270f, 90f, false)
    }
    drawPath(path, color, style = Stroke(width = stroke))
}

@Composable
private fun GrabHandle(onClose: () -> Unit) {
    val colors = TroupeTheme.colors
    Box(Modifier.fillMaxWidth().height(22.dp), contentAlignment = Alignment.Center) {
        // A 68dp-wide tap area round the 34x4 bar; Compose widens its height to the 48dp target.
        Box(
            Modifier
                .size(width = 68.dp, height = 22.dp)
                .clickable(interactionSource = null, indication = null, role = Role.Button, onClick = onClose)
                .semantics { contentDescription = "Close" },
            contentAlignment = Alignment.Center,
        ) {
            Box(
                Modifier
                    .size(width = 34.dp, height = 4.dp)
                    .background(colors.popoverEdge, TroupeRadii.Full),
            )
        }
    }
}

@Composable
private fun SheetHeader(title: String, showBack: Boolean, onBack: () -> Unit, actions: @Composable RowScope.() -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 46.dp)
            .padding(start = if (showBack) 6.dp else TroupeLayout.SheetInset, end = 8.dp, bottom = 2.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (showBack) HeaderAction(TroupeIcons.ArrowLeft, "Back", onBack, Modifier.mirrorInRtl())
        AnimatedContent(
            targetState = title,
            transitionSpec = {
                fadeIn(tween(TroupeDurations.QUICK)) togetherWith fadeOut(tween(TroupeDurations.QUICK))
            },
            modifier = Modifier.weight(1f),
            label = "sheet-title",
        ) { text ->
            NameLine(text, TroupeTheme.typography.sheetHeading, TroupeTheme.colors.foreground, Modifier.semantics { heading() })
        }
        actions()
    }
}

@Composable
private fun SheetViews(
    path: List<String>,
    bodyPadding: PaddingValues,
    bodySpacing: Dp,
    tall: (route: String?) -> Boolean,
    tallHeight: SheetHeight,
    spare: Dp,
    pinned: (@Composable (route: String?) -> Unit)?,
    footer: (@Composable (route: String?) -> Unit)?,
    touch: TouchWatch,
    content: @Composable ColumnScope.(route: String?) -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = TroupeTheme.colors
    val motion = TroupeTheme.motion
    val (buttons, bottomPadding) = sheetBottom()
    val pathTransition = updateTransition(targetState = path, label = "sheet-views")
    pathTransition.AnimatedContent(
        modifier = modifier.padding(bottom = buttons),
        transitionSpec = {
            val push = targetState.size >= initialState.size
            val slide = motion.sheet<IntOffset>(opening = push)
            val transform = when {
                motion.reduced -> EnterTransition.None togetherWith ExitTransition.None
                push -> slideInHorizontally(slide) { it } togetherWith
                    slideOutHorizontally(slide) { -(it * SUBVIEW_BENEATH_SHIFT).toInt() }
                else -> slideInHorizontally(slide) { -(it * SUBVIEW_BENEATH_SHIFT).toInt() } togetherWith
                    slideOutHorizontally(slide) { it }
            }
            // The deeper view is always on top: it slides in over the root, and out over it.
            transform.targetContentZIndex = targetState.size.toFloat()
            transform.using(SizeTransform(clip = true) { _, _ -> motion.sheet(opening = push) })
        },
        contentKey = { it.joinToString("\n") },
    ) { viewPath ->
        val popping = pathTransition.targetState.size < pathTransition.currentState.size
        val dim by transition.animateFloat(
            transitionSpec = { motion.sheet(opening = !popping) },
            label = "subview-dim",
        ) { state ->
            when {
                motion.reduced -> 0f
                state == EnterExitState.PreEnter && popping -> SUBVIEW_DIM
                state == EnterExitState.PostExit && !popping -> SUBVIEW_DIM
                else -> 0f
            }
        }
        SheetView(
            route = viewPath.lastOrNull(),
            padding = bodyPadding,
            spacing = bodySpacing,
            bottom = bottomPadding,
            tall = tall,
            tallHeight = tallHeight,
            spare = spare,
            pinned = pinned,
            footer = footer,
            touch = touch,
            content = content,
            modifier = Modifier.background(colors.popover).drawWithContent {
                drawContent()
                if (dim > 0f) drawRect(colors.overlay.copy(alpha = dim))
            },
        )
    }
}
