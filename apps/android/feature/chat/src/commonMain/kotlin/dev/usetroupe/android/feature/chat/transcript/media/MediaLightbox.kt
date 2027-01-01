package dev.usetroupe.android.feature.chat.transcript.media

import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChanged
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.DarkenBars
import dev.usetroupe.android.core.design.MenuMotion
import dev.usetroupe.android.core.design.SystemBackHandler
import dev.usetroupe.android.core.design.TroupeColors
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.rememberMenuMotion
import dev.usetroupe.android.core.design.sheet.coversPage
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

private const val MAX_ZOOM = 4f
private const val DOUBLE_TAP_ZOOM = 2.5f

/** Below this the page counts as unzoomed, so float drift after a pinch doesn't lock the pager. */
private const val ZOOM_EPSILON = 1.01f
private val DismissDistance = 120.dp
private val DismissFling = 1200.dp
private val FadeDistance = 400.dp

/** One page's pinch state. The lightbox holds one per item so it can read the current page's. */
@Stable
private class ZoomState {
    var scale by mutableFloatStateOf(1f)
    var offset by mutableStateOf(Offset.Zero)
    val zoomed: Boolean get() = scale > ZOOM_EPSILON

    fun reset() {
        scale = 1f
        offset = Offset.Zero
    }
}

/** Keeps a page scaled by [scale] about its centre covering its [size] box. */
internal fun clampPan(offset: Offset, scale: Float, size: IntSize): Offset {
    val maxX = size.width * (scale - 1f) / 2f
    val maxY = size.height * (scale - 1f) / 2f
    return Offset(offset.x.coerceIn(-maxX, maxX), offset.y.coerceIn(-maxY, maxY))
}

/**
 * v2 E5: the reply's images and videos full screen on `overlay`. Swipe between items, pinch or
 * double-tap to zoom (the pager holds still while zoomed), swipe down at 1x to close. Save and
 * share act on the current item and show only when given. Back closes. Opens and closes like a menu
 * ([motion]); a swipe down fades out from where it was let go.
 */
@Composable
fun MediaLightbox(
    items: List<ReplyMediaItem>,
    startIndex: Int,
    onDismiss: () -> Unit,
    onSave: ((ReplyMediaItem) -> Unit)?,
    onShare: ((ReplyMediaItem) -> Unit)?,
    motion: MenuMotion = rememberMenuMotion(visible = true),
) {
    if (items.isEmpty()) {
        LaunchedEffect(Unit) { onDismiss() }
        return
    }
    val colors = TroupeTheme.colors
    val reduced = TroupeTheme.reducedMotion
    val density = LocalDensity.current
    val scope = rememberCoroutineScope()
    val pager = rememberPagerState(initialPage = startIndex.coerceIn(0, items.lastIndex)) { items.size }
    val zooms = remember(items) { List(items.size) { ZoomState() } }
    val current = pager.currentPage.coerceIn(0, items.lastIndex)
    val zoomed by remember(zooms, current) { derivedStateOf { zooms[current].zoomed } }
    var drag by remember { mutableFloatStateOf(0f) }
    val dismissPx = with(density) { DismissDistance.toPx() }
    val flingPx = with(density) { DismissFling.toPx() }
    val fadePx = with(density) { FadeDistance.toPx() }
    val chromeAlpha = { 1f - (drag / fadePx).coerceIn(0f, 1f) }
    val dragState = rememberDraggableState { delta -> drag = (drag + delta).coerceAtLeast(0f) }
    val overlay = colors.overlay
    val onBar = colors.primaryForeground.copy(alpha = 0.9f)

    val focus = LocalFocusManager.current
    val keyboard = LocalSoftwareKeyboardController.current
    // The composer may have left the keyboard up, which would cover the thumbnails.
    LaunchedEffect(Unit) {
        focus.clearFocus()
        keyboard?.hide()
    }

    SystemBackHandler(onBack = onDismiss)
    DarkenBars(up = true, navigation = true)

    Box(Modifier.fillMaxSize().then(with(motion) { Modifier.menuFade() }).coversPage(items[current].alt).drawBehind { drawRect(overlay.copy(alpha = 1f - (drag / fadePx).coerceIn(0f, 1f) * 0.8f)) }) {
        Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing)) {
            Box(Modifier.fillMaxWidth().height(56.dp).padding(horizontal = 4.dp).graphicsLayer { alpha = chromeAlpha() }) {
                BarButton(TroupeIcons.X, "Close", onDismiss, Modifier.align(Alignment.CenterStart))
                if (items.size > 1) {
                    Text(
                        "${current + 1} of ${items.size}",
                        style = TroupeTheme.typography.numeric.copy(fontWeight = FontWeight.Medium),
                        color = onBar,
                        modifier = Modifier.align(Alignment.Center).semantics { liveRegion = LiveRegionMode.Polite },
                    )
                }
                Row(Modifier.align(Alignment.CenterEnd)) {
                    onSave?.takeIf { savesMedia(items[current]) }?.let { save -> BarButton(TroupeIcons.Download, "Save", { save(items[current]) }) }
                    onShare?.let { share -> BarButton(TroupeIcons.Share, "Share", { share(items[current]) }) }
                }
            }
            Box(
                Modifier
                    .weight(1f)
                    .fillMaxWidth()
                    .draggable(
                        state = dragState,
                        orientation = Orientation.Vertical,
                        enabled = !zoomed,
                        onDragStopped = { velocity ->
                            when {
                                drag > dismissPx || velocity > flingPx -> onDismiss()
                                reduced -> {
                                    drag = 0f
                                }
                                else -> scope.launch { animate(drag, 0f, animationSpec = spring(stiffness = Spring.StiffnessMediumLow)) { v, _ -> drag = v } }
                            }
                        },
                    ),
            ) {
                HorizontalPager(
                    state = pager,
                    modifier = Modifier.fillMaxSize().then(with(motion) { Modifier.menuScale(TransformOrigin.Center) }).graphicsLayer { translationY = drag },
                    pageSpacing = 16.dp,
                    userScrollEnabled = !zoomed,
                ) { page ->
                    LightboxPage(items[page], zooms[page], reduced, scope, current = page == current, start = page == startIndex)
                }
            }
            if (items.size > 1) {
                ThumbStrip(
                    items = items,
                    current = current,
                    reduced = reduced,
                    modifier = Modifier.graphicsLayer { alpha = chromeAlpha() },
                ) { index ->
                    scope.launch {
                        zooms[current].reset()
                        if (reduced) pager.scrollToPage(index) else pager.animateScrollToPage(index)
                    }
                }
            }
        }
    }
}

@Composable
private fun BarButton(icon: ImageVector, label: String, onClick: () -> Unit, modifier: Modifier = Modifier) {
    Box(
        modifier
            .size(48.dp)
            .clip(CircleShape)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, contentDescription = null, tint = TroupeTheme.colors.primaryForeground.copy(alpha = 0.9f), modifier = Modifier.size(20.dp))
    }
}

@Composable
private fun LightboxPage(item: ReplyMediaItem, zoom: ZoomState, reduced: Boolean, scope: CoroutineScope, current: Boolean, start: Boolean) {
    val label = item.alt.ifEmpty { if (item.kind == ReplyMediaKind.Video) "video" else "image" }
    Box(
        Modifier
            .fillMaxSize()
            .pinchZoom(zoom)
            .pointerInput(zoom, reduced) {
                detectTapGestures(
                    onDoubleTap = { tap ->
                        val center = Offset(size.width / 2f, size.height / 2f)
                        val targetScale = if (zoom.zoomed) 1f else DOUBLE_TAP_ZOOM
                        val targetOffset = if (targetScale == 1f) Offset.Zero else clampPan((tap - center) * (1f - targetScale), targetScale, size)
                        if (reduced) {
                            zoom.scale = targetScale
                            zoom.offset = targetOffset
                        } else {
                            val fromScale = zoom.scale
                            val fromOffset = zoom.offset
                            scope.launch {
                                animate(0f, 1f, animationSpec = tween(250, easing = TroupeEasing.Out)) { t, _ ->
                                    zoom.scale = fromScale + (targetScale - fromScale) * t
                                    zoom.offset = fromOffset + (targetOffset - fromOffset) * t
                                }
                            }
                        }
                    },
                )
            }
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier.fillMaxSize().graphicsLayer {
                scaleX = zoom.scale
                scaleY = zoom.scale
                translationX = zoom.offset.x
                translationY = zoom.offset.y
            },
            contentAlignment = Alignment.Center,
        ) {
            if (item.kind == ReplyMediaKind.Video) VideoPage(item, current, start) else ImagePage(item)
        }
    }
}

/**
 * Two fingers zoom about their centroid; once zoomed, one finger pans. At 1x a single finger is
 * left unconsumed so the pager and the swipe-down reach it.
 */
private fun Modifier.pinchZoom(zoom: ZoomState): Modifier = pointerInput(zoom) {
    awaitEachGesture {
        awaitFirstDown(requireUnconsumed = false)
        do {
            val event = awaitPointerEvent()
            if (event.changes.any { it.isConsumed }) break
            val fingers = event.changes.count { it.pressed }
            if (fingers >= 2 || zoom.zoomed) {
                val scale = (zoom.scale * event.calculateZoom()).coerceIn(1f, MAX_ZOOM)
                val applied = scale / zoom.scale
                val center = Offset(size.width / 2f, size.height / 2f)
                val centroid = event.calculateCentroid(useCurrent = false)
                val anchor = if (centroid == Offset.Unspecified) center else centroid
                val next = zoom.offset * applied + (anchor - center) * (1f - applied) + event.calculatePan()
                if (scale <= ZOOM_EPSILON) {
                    zoom.reset()
                } else {
                    zoom.scale = scale
                    zoom.offset = clampPan(next, scale, size)
                }
                event.changes.forEach { if (it.positionChanged()) it.consume() }
            }
        } while (event.changes.any { it.pressed })
    }
}

/** The full-size decode, showing the transcript's tile-size one (usually cached) until it lands. */
@Composable
private fun ImagePage(item: ReplyMediaItem) {
    val preview = rememberMediaImage(item.url, TILE_IMAGE_PX)
    val full = rememberMediaImage(item.url, FULL_IMAGE_PX)
    val bitmap = (full as? MediaImageState.Ready)?.bitmap ?: (preview as? MediaImageState.Ready)?.bitmap
    if (bitmap != null) {
        Image(bitmap, contentDescription = null, modifier = Modifier.fillMaxSize(), contentScale = ContentScale.Fit)
    } else {
        (full as? MediaImageState.Failed)?.let { ViewerFailedChip(item.name, it.why) }
    }
}

/** Why [name] is not shown, in the dark theme's colours: the viewer is black in a light app too. */
@Composable
internal fun ViewerFailedChip(name: String, why: MediaFailure, plays: Boolean = false) =
    TroupeTheme(dark = true, reducedMotion = TroupeTheme.reducedMotion) { MediaFailedChip(name, why, plays = plays) }

/** `.lbx .str`: 46dp thumbnails 6dp apart, the rest at half opacity, the current one ringed. */
@Composable
private fun ThumbStrip(items: List<ReplyMediaItem>, current: Int, reduced: Boolean, modifier: Modifier = Modifier, onPick: (Int) -> Unit) {
    val listState = rememberLazyListState(initialFirstVisibleItemIndex = (current - 2).coerceAtLeast(0))
    LaunchedEffect(current) {
        val target = (current - 2).coerceAtLeast(0)
        if (reduced) listState.scrollToItem(target) else listState.animateScrollToItem(target)
    }
    LazyRow(
        state = listState,
        modifier = modifier.fillMaxWidth().padding(vertical = 16.dp),
        contentPadding = PaddingValues(horizontal = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
    ) {
        itemsIndexed(items, key = { index, _ -> index }) { index, item ->
            Thumb(item, selected = index == current, label = "Show ${index + 1} of ${items.size}") { onPick(index) }
        }
    }
}

private val ThumbShape = RoundedCornerShape(10.dp)

@Composable
private fun Thumb(item: ReplyMediaItem, selected: Boolean, label: String, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val bitmap = if (item.kind == ReplyMediaKind.Video) {
        rememberVideoInfo(item.url)?.poster
    } else {
        (rememberMediaImage(item.url, TILE_IMAGE_PX) as? MediaImageState.Ready)?.bitmap
    }
    Box(
        Modifier
            .size(46.dp)
            .graphicsLayer { alpha = if (selected) 1f else 0.5f }
            .clip(ThumbShape)
            // White rings and glyphs are drawn on it.
            .background(TroupeColors.Dark.muted)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics {
                contentDescription = label
                this.selected = selected
            },
        contentAlignment = Alignment.Center,
    ) {
        if (bitmap != null) {
            Image(bitmap, contentDescription = null, modifier = Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        }
        if (item.kind == ReplyMediaKind.Video) {
            PlayGlyph(12.dp, colors.primaryForeground)
        }
        if (selected) {
            Box(Modifier.matchParentSize().border(2.dp, colors.primaryForeground, ThumbShape))
        }
    }
}
