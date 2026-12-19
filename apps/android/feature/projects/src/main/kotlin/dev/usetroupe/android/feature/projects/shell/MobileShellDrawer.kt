package dev.usetroupe.android.feature.projects.shell

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.changedToUpIgnoreConsumed
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.PopoverAnchor
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.fadeEnd
import dev.usetroupe.android.core.design.hairlineTop
import dev.usetroupe.android.core.design.popoverAnchor
import dev.usetroupe.android.core.design.troupeShadow
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/**
 * `MobileShellDrawer` (`components/mobile/MobileShellDrawer.tsx:237-615`) as a full-screen left
 * overlay inside the caller's layout:
 *
 * - The panel is full width, `background`, with the top safe-area inset. It slides in over 300ms
 *   and out over 200ms on the drawer ease, over an `overlay` scrim at 80%.
 * - Header: the project row (avatar, name, `branch · mode`, chevron) beside the 44dp ✕; then the
 *   host row (Server icon, name, chevron); the section track; the search field; the scrolling chat
 *   list; and the footer (Settings, New chat).
 * - Swipe left to dismiss: 8dp slop, horizontal axis lock only, 1:1 tracking, a 0.2x rightward
 *   rubber band, and a release past min(80dp, 20% of the width) or faster than 0.15dp/ms closes it.
 *   System back closes it too.
 * - [hostPicker] draws the computer picker, a popover under the host row (`HostSwitcher` in the
 *   drawer, `MobileShellDrawer.tsx:414-418`), as the last child of the panel; it gets the host
 *   row's anchor.
 */
@Composable
fun MobileShellDrawerOverlay(
    open: Boolean,
    state: ShellUiState,
    onEvent: (ShellEvent) -> Unit,
    modifier: Modifier = Modifier,
    hostPicker: @Composable BoxScope.(PopoverAnchor) -> Unit = {},
) {
    val colors = TroupeTheme.colors
    val reduced = TroupeTheme.reducedMotion
    val density = LocalDensity.current
    val scope = rememberCoroutineScope()
    val dismiss by rememberUpdatedState { onEvent(ShellEvent.CloseDrawer) }
    val hostAnchor = remember { PopoverAnchor() }

    val progress = remember { Animatable(if (open && reduced) 1f else 0f) }
    var rendered by remember { mutableStateOf(open) }
    var dragPx by remember { mutableFloatStateOf(0f) }
    var settle by remember { mutableStateOf<Job?>(null) }

    LaunchedEffect(open) {
        if (open) {
            rendered = true
            dragPx = 0f
            progress.animateTo(
                1f,
                tween(if (reduced) 0 else TroupeDurations.SHEET_OPEN, easing = TroupeEasing.Drawer),
            )
        } else {
            progress.animateTo(
                0f,
                tween(if (reduced) 0 else TroupeDurations.SHEET_CLOSE, easing = TroupeEasing.Drawer),
            )
            rendered = false
            dragPx = 0f
        }
    }

    BackHandler(enabled = open) { dismiss() }

    if (!rendered) return

    fun settleTo(targetPx: Float, then: () -> Unit = {}) {
        settle?.cancel()
        if (reduced) {
            dragPx = targetPx
            then()
            return
        }
        settle = scope.launch {
            animate(
                dragPx,
                targetPx,
                animationSpec = tween(TroupeDurations.SHEET_SETTLE, easing = TroupeEasing.Drawer),
            ) { value, _ -> dragPx = value }
            settle = null
            then()
        }
    }

    BoxWithConstraints(modifier.fillMaxSize()) {
        val widthPx = constraints.maxWidth
        val widthDp = widthPx / density.density
        val dragDp = dragPx / density.density

        Box(
            Modifier
                .fillMaxSize()
                .graphicsLayer { alpha = progress.value * DrawerSwipe.scrimFactor(dragDp, widthDp) }
                .background(colors.overlay.copy(alpha = 0.8f))
                .pointerInput(Unit) { detectTapGestures { dismiss() } },
        )

        Column(
            Modifier
                .fillMaxSize()
                .graphicsLayer {
                    translationX = -(1f - progress.value) * size.width + dragPx
                }
                .background(colors.background)
                .pointerInput(reduced, widthPx) {
                    awaitEachGesture {
                        val down = awaitFirstDown(requireUnconsumed = false)
                        // Catching the drawer mid-settle resumes from where it is.
                        val caught = settle?.isActive == true
                        settle?.cancel()
                        settle = null
                        val px = density.density
                        val baseDp = if (caught) DrawerSwipe.rawFor(dragPx / px) else 0f
                        val startX = down.position.x
                        val startY = down.position.y
                        var dragging = caught
                        var lastX = startX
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
                            val dxDp = (change.position.x - startX) / px
                            val dyDp = (change.position.y - startY) / px
                            if (!dragging) {
                                if (!DrawerSwipe.passedSlop(dxDp, dyDp)) continue
                                if (!DrawerSwipe.isHorizontalLock(dxDp, dyDp) ||
                                    !DrawerSwipe.canStartAtRest(dxDp)
                                ) {
                                    // A vertical scroll or a rightward pull at rest: not a drag.
                                    return@awaitEachGesture
                                }
                                dragging = true
                            }
                            val dt = (change.uptimeMillis - lastT).coerceAtLeast(1L)
                            velocity = ((change.position.x - lastX) / px) / dt
                            lastX = change.position.x
                            lastT = change.uptimeMillis
                            change.consume()
                            dragPx = DrawerSwipe.offsetFor(baseDp + dxDp) * px
                        }
                        if (!dragging) return@awaitEachGesture
                        val dismissed = DrawerSwipe.shouldDismiss(
                            offsetDp = dragPx / px,
                            widthDp = widthPx / px,
                            velocityDpPerMs = velocity,
                            msSinceLastMove = releaseT - lastT,
                            cancelled = !released,
                        )
                        if (dismissed) {
                            settleTo(-widthPx.toFloat()) { dismiss() }
                        } else {
                            settleTo(0f)
                        }
                    }
                },
        ) {
            Box(Modifier.fillMaxSize()) {
                Column(Modifier.fillMaxSize().statusBarsPadding()) {
                    DrawerHeader(state = state, onEvent = onEvent)
                    DrawerHostRow(state = state, anchor = hostAnchor, onEvent = onEvent)
                    DrawerSectionTrack()
                    DrawerSearch(
                        query = state.search,
                        onQueryChange = { onEvent(ShellEvent.SetSearch(it)) },
                    )
                    Column(
                        Modifier
                            .weight(1f)
                            .fillMaxWidth()
                            .verticalScroll(rememberScrollState()),
                    ) {
                        DrawerChatList(
                            model = state.chatList,
                            nowMs = state.nowMs,
                            moreChats = state.moreChats,
                            onEvent = onEvent,
                        )
                    }
                    DrawerFooter(state = state, onEvent = onEvent)
                }
                hostPicker(hostAnchor)
            }
        }
    }
}

/** The project row beside the ✕ (`MobileShellDrawer.tsx:383-412`). */
@Composable
private fun DrawerHeader(state: ShellUiState, onEvent: (ShellEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val interaction = remember { MutableInteractionSource() }
    val project = state.project
    Box(
        Modifier
            .fillMaxWidth()
            .padding(start = 8.dp, end = 2.dp, top = 2.dp, bottom = 8.dp),
    ) {
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 44.dp)
                .padding(end = 44.dp)
                .background(pressedRowFill(interaction), TroupeRadii.LgShape)
                .clickable(
                    interactionSource = interaction,
                    indication = null,
                    role = Role.Button,
                    onClickLabel = "Projects",
                    onClick = { onEvent(ShellEvent.OpenProjectSwitcher) },
                )
                .padding(horizontal = 12.dp, vertical = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            ProjectAvatar(project, size = 20.dp)
            Column(Modifier.weight(1f)) {
                Text(
                    text = project?.name ?: "No project",
                    style = type.row.copy(fontWeight = FontWeight.Medium),
                    color = colors.foreground,
                    maxLines = 1,
                    softWrap = false,
                    overflow = TextOverflow.Clip,
                    modifier = Modifier.fillMaxWidth().fadeEnd(),
                )
                if (project?.detail != null) {
                    Text(
                        text = project.detail,
                        style = type.caption,
                        color = colors.mutedForeground,
                        maxLines = 1,
                        softWrap = false,
                        overflow = TextOverflow.Clip,
                        modifier = Modifier.fillMaxWidth().fadeEnd(),
                    )
                }
            }
            Icon(
                TroupeIcons.ChevronDown,
                contentDescription = null,
                tint = colors.mutedForeground,
                modifier = Modifier.size(16.dp),
            )
        }
        TroupeIconButton(
            icon = TroupeIcons.X,
            contentDescription = "Close",
            onClick = { onEvent(ShellEvent.CloseDrawer) },
            iconSize = 16.dp,
            modifier = Modifier.align(Alignment.TopEnd),
        )
    }
}

/** The host row (`HostSwitcher variant="row"`, `components/HostSwitcher.tsx:600-616`). */
@Composable
private fun DrawerHostRow(state: ShellUiState, anchor: PopoverAnchor, onEvent: (ShellEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 8.dp)
            .padding(bottom = 4.dp)
            .testTag("host-row")
            .popoverAnchor(anchor)
            .heightIn(min = 40.dp)
            .background(pressedRowFill(interaction), TroupeRadii.LgShape)
            .clickable(
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClick = { onEvent(ShellEvent.OpenHostSwitcher) },
            )
            .padding(horizontal = 12.dp, vertical = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            if (state.host?.kind == HostKind.Local) TroupeIcons.Monitor else TroupeIcons.Server,
            contentDescription = null,
            tint = colors.mutedForeground,
            modifier = Modifier.size(16.dp),
        )
        Text(
            text = state.host?.name ?: "No host",
            style = TroupeTheme.typography.row.copy(fontWeight = FontWeight.Medium),
            color = colors.foreground,
            maxLines = 1,
            softWrap = false,
            overflow = TextOverflow.Clip,
            modifier = Modifier.weight(1f).fadeEnd(),
        )
        Icon(
            TroupeIcons.ChevronDown,
            contentDescription = null,
            tint = colors.mutedForeground,
            modifier = Modifier.size(14.dp),
        )
    }
}

/** One section tab of the drawer's track (`SECTION_NAV`, `MobileShellDrawer.tsx:94-104`). */
private enum class DrawerSection(val label: String, val icon: ImageVector, val onAndroid: Boolean) {
    Chats("Chats", TroupeIcons.MessageSquare, onAndroid = true),
    Terminals("Terminals", TroupeIcons.Terminal, onAndroid = false),
    Editors("Editors", TroupeIcons.FileCode, onAndroid = false),
    GitHub("GitHub", TroupeIcons.Github, onAndroid = false),
}

/**
 * The section track (`MobileShellDrawer.tsx:419-458`): four equal 44dp icon tabs in a `secondary`
 * pill with 4dp padding, the current one on `background` with `shadow-sm`. Chats is the only
 * section this app lists, so it is always current; the other three show where the PWA keeps them
 * but are disabled at half opacity rather than tappable with nothing behind them.
 */
@Composable
private fun DrawerSectionTrack() {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .testTag("drawer-sections")
            .padding(horizontal = 8.dp)
            .padding(bottom = 8.dp)
            .background(colors.secondary, TroupeRadii.Full)
            .padding(4.dp)
            .semantics { contentDescription = "Sections" },
        horizontalArrangement = Arrangement.spacedBy(2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        DrawerSection.entries.forEach { section ->
            val current = section == DrawerSection.Chats
            Box(
                Modifier
                    .weight(1f)
                    .heightIn(min = 44.dp)
                    .then(
                        if (current) {
                            Modifier.troupeShadow(TroupeTheme.shadows.sm, TroupeRadii.Full, fill = colors.background)
                        } else {
                            Modifier
                        },
                    )
                    .alpha(if (section.onAndroid) 1f else DISABLED_ALPHA)
                    .semantics {
                        contentDescription = section.label
                        if (current) selected = true
                        if (!section.onAndroid) {
                            disabled()
                            stateDescription = "Not available on Android"
                        }
                    },
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    section.icon,
                    contentDescription = null,
                    tint = if (current) colors.foreground else colors.mutedForeground,
                    modifier = Modifier.size(18.dp),
                )
            }
        }
    }
}

/** `disabled:opacity-50`, the web's disabled control. */
private const val DISABLED_ALPHA = 0.5f

/** The search field: 44dp, `secondary`, fully rounded, 16sp text, a 14dp glyph and a clear ✕. */
@Composable
private fun DrawerSearch(
    query: String,
    onQueryChange: (String) -> Unit,
) {
    val colors = TroupeTheme.colors
    val style = TroupeTheme.typography.field.copy(color = colors.foreground)
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 8.dp)
            .padding(bottom = 8.dp)
            .testTag("drawer-search")
            .height(44.dp)
            .background(colors.secondary, TroupeRadii.Full)
            .padding(start = 12.dp, end = if (query.isEmpty()) 12.dp else 0.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            TroupeIcons.Search,
            contentDescription = null,
            tint = colors.mutedForeground,
            modifier = Modifier.size(14.dp),
        )
        BasicTextField(
            value = query,
            onValueChange = onQueryChange,
            singleLine = true,
            textStyle = style,
            cursorBrush = SolidColor(colors.foreground),
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.None,
                autoCorrectEnabled = false,
                imeAction = ImeAction.Search,
            ),
            modifier = Modifier
                .weight(1f)
                .semantics { contentDescription = "Search chats" },
            decorationBox = { inner ->
                Box(contentAlignment = Alignment.CenterStart) {
                    if (query.isEmpty()) {
                        Text(
                            text = "Search chats…",
                            style = style,
                            color = colors.mutedForeground,
                            maxLines = 1,
                        )
                    }
                    inner()
                }
            },
        )
        if (query.isNotEmpty()) {
            TroupeIconButton(
                icon = TroupeIcons.X,
                contentDescription = "Clear search",
                onClick = { onQueryChange("") },
                iconSize = 16.dp,
                tint = colors.mutedForeground,
            )
        }
    }
}

/**
 * The footer's icon slots this app does not fill: Snapshots, Git history and Automations
 * (`MobileShellDrawer.tsx:555-603`). They stay empty so Settings keeps its slot's width at the
 * left edge, as on the PWA, instead of stretching across the row.
 */
private const val FOOTER_SLOTS_NOT_ON_ANDROID = 3

/** The pinned footer: Settings, then the primary New chat pill (`MobileShellDrawer.tsx:542-614`). */
@Composable
private fun DrawerFooter(state: ShellUiState, onEvent: (ShellEvent) -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .hairlineTop(colors.border.copy(alpha = 0.6f), TroupeHairline.Regular)
            .navigationBarsPadding()
            .padding(horizontal = 8.dp)
            .padding(top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        FooterIconButton(
            icon = TroupeIcons.Settings,
            contentDescription = "Settings",
            onClick = { onEvent(ShellEvent.OpenSettings) },
            modifier = Modifier.weight(1f).testTag("drawer-settings"),
        )
        Spacer(Modifier.weight(FOOTER_SLOTS_NOT_ON_ANDROID.toFloat()))
        TroupeButton(
            text = "New chat",
            onClick = { onEvent(ShellEvent.NewChat) },
            size = TroupeButtonSize.Sm,
            enabled = state.canNewChat,
            leadingIcon = TroupeIcons.Plus,
            modifier = Modifier.padding(start = 4.dp).testTag("drawer-new-chat"),
        )
    }
}

/** A footer ghost icon button that shares the row's width, 44dp tall (`FOOTER_ICON_CLASS`). */
@Composable
private fun FooterIconButton(
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    contentDescription: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    Box(
        modifier
            .height(44.dp)
            .background(pressedRowFill(interaction), TroupeRadii.LgShape)
            .clickable(
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .semantics { this.contentDescription = contentDescription },
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, contentDescription = null, tint = colors.foreground, modifier = Modifier.size(16.dp))
    }
}
