package dev.usetroupe.android.feature.projects.terminal

import android.content.ClipboardManager
import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.rememberScrollableState
import androidx.compose.foundation.gestures.scrollable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineBottom
import dev.usetroupe.android.core.design.hairlineTop
import dev.usetroupe.android.core.design.troupeShadow
import dev.usetroupe.android.core.terminal.ScreenLine
import dev.usetroupe.android.core.terminal.TerminalKey
import dev.usetroupe.android.feature.projects.shell.ShellText
import kotlin.math.roundToInt

/** The canvas inset (`.e-term` padding: 6 12 0). */
private val CanvasSide = 12.dp
private val CanvasTop = 6.dp

/** The selection menu's row (`.e-menu .r1 span`). */
private val MenuHeight = 44.dp

/**
 * One terminal full screen (`e-session`, `e-session-read`, `e-exited`, `e-actions`): the header,
 * the drawn output, and under it the extra keys while typing, the Tap to type bar while reading,
 * or the exited panel. No tab bar.
 */
@Composable
fun TerminalSessionScreen(
    state: TerminalSessionUiState,
    onEvent: (TerminalSessionEvent) -> Unit,
    modifier: Modifier = Modifier,
) {
    TerminalSessionContent(state = state, onEvent = onEvent, modifier = modifier)
}

/**
 * [TerminalSessionScreen] with two hooks for screenshots, which cannot raise a keyboard:
 * [keysShown] draws the extra keys as if the input had focus, and [initialSelection] starts with
 * a held selection and its menu.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun TerminalSessionContent(
    state: TerminalSessionUiState,
    onEvent: (TerminalSessionEvent) -> Unit,
    modifier: Modifier = Modifier,
    keysShown: Boolean = false,
    initialSelection: TerminalSelection? = null,
) {
    val colors = TroupeTheme.colors
    val context = LocalContext.current
    val events by rememberUpdatedState(onEvent)
    val latest by rememberUpdatedState(state)
    val palette = remember(colors) { TerminalPalette.from(colors) }
    val renderer = rememberTerminalRenderer(state.fontSize)
    val input = remember { InputHolder() }
    var inputFocused by remember { mutableStateOf(false) }
    var sticky by remember { mutableStateOf(StickyModifiers.None) }
    var selection by remember { mutableStateOf(initialSelection) }
    var menuOpen by remember { mutableStateOf(initialSelection != null) }
    val canType = !state.readOnly && state.exited == null
    val showKeys = canType && (inputFocused || keysShown)

    fun apply(press: KeyPress) {
        press.events.forEach { events(it) }
        sticky = press.modifiers
    }

    fun paste() {
        if (latest.readOnly) return
        readClipboard(context)?.let { events(TerminalSessionEvent.Paste(it)) }
    }

    val sink = remember {
        object : TerminalInputSink {
            override fun onText(text: String, ctrl: Boolean, alt: Boolean) = apply(TerminalKeys.typed(text, sticky, ctrl, alt))

            override fun onKey(key: TerminalKey) = apply(TerminalKeys.named(key))

            override fun onFocus(focused: Boolean) {
                inputFocused = focused
            }
        }
    }

    // Closing the keyboard (back, or the IME's own button) ends typing: the read bar comes back.
    val imeVisible = WindowInsets.isImeVisible
    var imeWasVisible by remember { mutableStateOf(false) }
    LaunchedEffect(imeVisible) {
        if (imeWasVisible && !imeVisible) input.view?.clearFocus()
        imeWasVisible = imeVisible
    }

    Box(modifier.fillMaxSize().background(colors.background)) {
        Column(
            Modifier
                .fillMaxSize()
                .statusBarsPadding()
                .navigationBarsPadding()
                .imePadding(),
        ) {
            SessionTopBar(state = state, onEvent = onEvent)
            Box(Modifier.weight(1f).fillMaxWidth()) {
                TerminalArea(
                    state = state,
                    palette = palette,
                    renderer = renderer,
                    selection = selection,
                    onTap = {
                        when {
                            selection != null -> {
                                selection = null
                                menuOpen = false
                            }
                            canType -> input.view?.showKeyboard()
                        }
                    },
                    onSelection = { next, settled ->
                        selection = next
                        menuOpen = settled && next != null
                    },
                    onEvent = { events(it) },
                )
                if (state.scrolledBack > 0) {
                    JumpPill(newLines = state.newLines, onClick = { events(TerminalSessionEvent.JumpToLatest) })
                }
                val held = selection
                if (held != null && menuOpen) {
                    SelectionMenu(
                        selection = held,
                        cellHeightPx = renderer.cell.height,
                        canPaste = !state.readOnly,
                        onCopy = {
                            events(TerminalSessionEvent.Copy(selectionText(latest.lines, held)))
                            selection = null
                            menuOpen = false
                        },
                        onPaste = {
                            paste()
                            selection = null
                            menuOpen = false
                        },
                        onSelectAll = { selection = selectAll(latest.lines) },
                    )
                }
                if (canType) {
                    AndroidView(
                        factory = { ctx -> TerminalInputView(ctx).also { input.view = it } },
                        update = { it.sink = sink },
                        onRelease = {
                            it.hideKeyboard()
                            it.sink = null
                            input.view = null
                            inputFocused = false
                        },
                        modifier = Modifier.size(1.dp),
                    )
                }
            }
            val exited = state.exited
            when {
                exited != null -> ExitedPanel(
                    exited = exited,
                    readOnly = state.readOnly,
                    onRestart = { events(TerminalSessionEvent.Restart) },
                    onClose = { events(TerminalSessionEvent.CloseTerminal) },
                )
                showKeys -> TerminalExtraKeys(
                    armed = sticky,
                    onKey = { key ->
                        if (key == ExtraKey.Paste) paste()
                        apply(TerminalKeys.press(key, sticky))
                    },
                )
                else -> ReadBar(
                    readOnly = state.readOnly,
                    fontSize = state.fontSize,
                    onTapToType = { input.view?.showKeyboard() },
                    onFontSize = { events(TerminalSessionEvent.FontSize(it)) },
                )
            }
        }
        SessionSheets(state = state, onEvent = onEvent)
        TerminalToast(state.toast) { events(TerminalSessionEvent.ToastShown) }
    }
}

/** The input view, once its factory ran; gone while the screen cannot type. */
private class InputHolder {
    var view: TerminalInputView? = null
}

/** The clipboard's text, or null when it holds none. */
internal fun readClipboard(context: Context): String? {
    val clip = context.getSystemService(ClipboardManager::class.java)?.primaryClip ?: return null
    if (clip.itemCount == 0) return null
    return clip.getItemAt(0).coerceToText(context)?.toString()?.takeIf { it.isNotEmpty() }
}

@Composable
private fun SessionTopBar(state: TerminalSessionUiState, onEvent: (TerminalSessionEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val label = state.status.label()
    TerminalTopBar(
        title = state.name,
        onBack = { onEvent(TerminalSessionEvent.Back) },
        statusWord = label?.word,
        modifier = Modifier.hairlineBottom(colors.border),
        trailing = {
            TroupeIconButton(
                icon = TroupeIcons.MoreHorizontal,
                contentDescription = TerminalLabels.ACTIONS,
                onClick = { onEvent(TerminalSessionEvent.OpenActions) },
                tint = colors.secondaryForeground,
            )
        },
    ) {
        if (label != null && (label.spinner || label.tone != StatusTone.Muted)) StatusMark(label, spinnerSize = 11.dp)
        Text(
            text = state.detail,
            style = ShellText.meta,
            color = colors.mutedForeground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/**
 * The drawn output and its touch: a tap raises the keyboard (or drops a held selection), a
 * vertical drag or fling scrolls whole lines of history, and a long-press selects the word under
 * the finger, extended by dragging. Every layout or IME change re-fits the grid and reports it.
 */
@Composable
private fun BoxScope.TerminalArea(
    state: TerminalSessionUiState,
    palette: TerminalPalette,
    renderer: TerminalRenderer,
    selection: TerminalSelection?,
    onTap: () -> Unit,
    onSelection: (selection: TerminalSelection?, settled: Boolean) -> Unit,
    onEvent: (TerminalSessionEvent) -> Unit,
) {
    val colors = TroupeTheme.colors
    val haptics = LocalHapticFeedback.current
    val latest by rememberUpdatedState(state)
    val tap by rememberUpdatedState(onTap)
    val select by rememberUpdatedState(onSelection)
    val send by rememberUpdatedState(onEvent)
    val held by rememberUpdatedState(selection)
    var size by remember { mutableStateOf(IntSize.Zero) }
    var heightPx by remember { mutableIntStateOf(0) }

    LaunchedEffect(size, renderer) {
        if (size.width == 0 || size.height == 0) return@LaunchedEffect
        val (cols, rows) = renderer.grid(size)
        if (cols != latest.cols || rows != latest.rows) send(TerminalSessionEvent.Resize(cols, rows))
    }

    val tracker = remember { ScrollTracker() }
    SideEffect { tracker.sync(scrolledBack = state.scrolledBack, scrollback = state.scrollbackLines) }
    val scrollState = rememberScrollableState { delta ->
        tracker.consume(delta, renderer.cell.height) { lines -> send(TerminalSessionEvent.Scroll(lines)) }
    }

    fun cellAt(offset: androidx.compose.ui.geometry.Offset): CellPos {
        val pos = renderer.cellAt(offset)
        return pos.copy(row = pos.row.coerceAtMost((latest.lines.size - 1).coerceAtLeast(0)))
    }

    TerminalCanvas(
        lines = state.lines,
        cursor = state.cursor,
        selection = selection,
        palette = palette,
        renderer = renderer,
        selectionFill = colors.foreground.copy(alpha = 0.20f),
        heightPx = heightPx,
        modifier = Modifier
            .matchParentSize()
            .padding(start = CanvasSide, end = CanvasSide, top = CanvasTop)
            .onSizeChanged {
                size = it
                heightPx = it.height
            }
            .scrollable(scrollState, Orientation.Vertical)
            .pointerInput(Unit) { detectTapGestures(onTap = { tap() }) }
            .pointerInput(renderer) {
                detectDragGesturesAfterLongPress(
                    onDragStart = { offset ->
                        haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                        select(wordSelection(latest.lines, cellAt(offset)), false)
                    },
                    onDrag = { change, _ ->
                        held?.let { select(it.copy(focus = cellAt(change.position)), false) }
                        change.consume()
                    },
                    onDragEnd = { select(held, true) },
                    onDragCancel = { select(held, true) },
                )
            },
    )
}

/**
 * Turns drag pixels into whole lines of scrollback. Positive goes back into history, bounded by
 * the lines kept above the screen; negative comes back towards the live screen. It counts what it
 * sent until the next state arrives, so a fast fling cannot overshoot either end.
 */
internal class ScrollTracker {
    private var scrolledBack = 0
    private var scrollback = 0
    private var pending = 0f

    fun sync(scrolledBack: Int, scrollback: Int) {
        this.scrolledBack = scrolledBack
        this.scrollback = scrollback
    }

    /** Takes [delta] px; returns the px used, less than [delta] at either end so a fling stops. */
    fun consume(delta: Float, lineHeight: Float, send: (Int) -> Unit): Float {
        if (lineHeight <= 0f) return 0f
        if (delta > 0f && scrolledBack >= scrollback || delta < 0f && scrolledBack <= 0) {
            pending = 0f
            return 0f
        }
        pending += delta
        val lines = (pending / lineHeight).toInt()
        if (lines == 0) return delta
        val clamped = lines.coerceIn(-scrolledBack, scrollback - scrolledBack)
        if (clamped != 0) {
            scrolledBack += clamped
            send(clamped)
        }
        if (clamped != lines) {
            pending = 0f
            return delta - (lines - clamped) * lineHeight
        }
        pending -= lines * lineHeight
        return delta
    }
}

/** `.e-jump`: back to the live end, with how much arrived meanwhile. */
@Composable
private fun BoxScope.JumpPill(newLines: Int, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(20.dp)
    val more = when (newLines) {
        0 -> null
        1 -> "1 new line"
        else -> "$newLines new lines"
    }
    Row(
        Modifier
            .align(Alignment.BottomCenter)
            .padding(bottom = 12.dp)
            .height(40.dp)
            .troupeShadow(TroupeTheme.shadows.pill, shape, fill = colors.popover)
            .border(TroupeHairline.Thin, colors.border, shape)
            .clip(shape)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics(mergeDescendants = true) {
                contentDescription = if (more == null) "Jump to latest" else "Jump to latest, $more"
            }
            .padding(start = 12.dp, end = 14.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TroupeIcons.ArrowDown, contentDescription = null, tint = colors.foreground, modifier = Modifier.size(16.dp))
        Text("Jump to latest", style = TerminalText.menuItem, color = colors.foreground, maxLines = 1)
        if (more != null) Text("· $more", style = ShellText.meta, color = colors.mutedForeground, maxLines = 1)
    }
}

/**
 * `.e-menu`: Copy, Paste and Select all over a held selection: above its first row, or under its
 * last when there is no room above.
 */
@Composable
private fun BoxScope.SelectionMenu(
    selection: TerminalSelection,
    cellHeightPx: Float,
    canPaste: Boolean,
    onCopy: () -> Unit,
    onPaste: () -> Unit,
    onSelectAll: () -> Unit,
) {
    val colors = TroupeTheme.colors
    val density = LocalDensity.current
    val shape = RoundedCornerShape(14.dp)
    val offset = with(density) {
        val gap = 8.dp.toPx()
        val above = CanvasTop.toPx() + selection.start.row * cellHeightPx - MenuHeight.toPx() - gap
        val y = if (above >= gap) above else CanvasTop.toPx() + (selection.end.row + 1) * cellHeightPx + gap
        IntOffset(CanvasSide.roundToPx(), y.roundToInt())
    }
    Row(
        Modifier
            .align(Alignment.TopStart)
            .offset { offset }
            .widthIn(max = if (canPaste) 300.dp else 220.dp)
            .fillMaxWidth()
            .height(MenuHeight)
            .troupeShadow(TroupeTheme.shadows.menu, shape, fill = colors.popover)
            .border(TroupeHairline.Thin, colors.border, shape)
            .clip(shape),
    ) {
        MenuCell("Copy", Modifier.weight(1f), onCopy)
        if (canPaste) {
            MenuDivider()
            MenuCell("Paste", Modifier.weight(1f), onPaste)
        }
        MenuDivider()
        MenuCell("Select all", Modifier.weight(1.3f), onSelectAll)
    }
}

@Composable
private fun MenuCell(label: String, modifier: Modifier, onClick: () -> Unit) {
    Box(
        modifier.fillMaxHeight().clickable(role = Role.Button, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Text(label, style = TerminalText.menuItem, color = TroupeTheme.colors.foreground, maxLines = 1)
    }
}

@Composable
private fun MenuDivider() {
    Box(Modifier.fillMaxHeight().width(TroupeHairline.Thin).background(TroupeTheme.colors.border))
}

/** `.e-ttb`: Tap to type (or the view-only note) and the text size stepper. */
@Composable
private fun ReadBar(readOnly: Boolean, fontSize: Int, onTapToType: () -> Unit, onFontSize: (Int) -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .background(colors.background)
            .hairlineTop(colors.border)
            .padding(start = 6.dp, end = 8.dp, top = 6.dp, bottom = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(
            Modifier
                .weight(1f)
                .height(48.dp)
                .clip(RoundedCornerShape(14.dp))
                .then(if (readOnly) Modifier else Modifier.clickable(role = Role.Button, onClick = onTapToType))
                .padding(horizontal = 12.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(
                if (readOnly) TroupeIcons.Eye else TroupeIcons.Keyboard,
                contentDescription = null,
                tint = colors.mutedForeground,
                modifier = Modifier.size(20.dp),
            )
            Text(
                text = if (readOnly) "View only on this computer" else "Tap to type",
                style = TroupeTheme.typography.row,
                color = colors.mutedForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Row(
            Modifier.background(colors.muted, RoundedCornerShape(12.dp)).padding(2.dp),
            horizontalArrangement = Arrangement.spacedBy(2.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            TroupeIconButton(
                icon = TroupeIcons.Minus,
                contentDescription = "Smaller text",
                onClick = { onFontSize(-1) },
                enabled = fontSize > TerminalSessionUiState.MIN_FONT_SIZE,
                tint = colors.secondaryForeground,
            )
            Text(
                text = fontSize.toString(),
                style = ShellText.chipCount.copy(fontSize = TerminalText.keyLabel.fontSize),
                color = colors.secondaryForeground,
                textAlign = TextAlign.Center,
                modifier = Modifier.widthIn(min = 26.dp),
            )
            TroupeIconButton(
                icon = TroupeIcons.Plus,
                contentDescription = "Larger text",
                onClick = { onFontSize(1) },
                enabled = fontSize < TerminalSessionUiState.MAX_FONT_SIZE,
                tint = colors.secondaryForeground,
            )
        }
    }
}

/**
 * `e-exited`: what happened, the last error when there was one, Restart (the one blue button) and
 * Close. A clean exit says "Exited" with a muted dot and no alarm.
 */
@Composable
private fun ExitedPanel(exited: ExitedUi, readOnly: Boolean, onRestart: () -> Unit, onClose: () -> Unit) {
    val colors = TroupeTheme.colors
    val failed = exitFailed(exited.code)
    val shape = RoundedCornerShape(topStart = 20.dp, topEnd = 20.dp)
    Column(
        Modifier
            .fillMaxWidth()
            .troupeShadow(TroupeTheme.shadows.panel, shape, fill = colors.card)
            .hairlineTop(colors.border)
            .padding(start = 16.dp, end = 16.dp, top = 14.dp, bottom = 12.dp),
    ) {
        Row(
            Modifier.semantics(mergeDescendants = true) {},
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                Modifier.size(6.dp).background(
                    if (failed) colors.destructive else colors.mutedForeground.copy(alpha = 0.6f),
                    TroupeRadii.Full,
                ),
            )
            Text(
                text = exitedWord(exited.code),
                style = TerminalText.menuItem,
                color = if (failed) colors.destructive else colors.foreground,
                maxLines = 1,
            )
            exited.whenLabel?.let {
                Text(text = "· $it", style = TerminalText.intro, color = colors.mutedForeground, maxLines = 1)
            }
        }
        val body = when {
            !failed -> "The shell ended. Its output is kept above."
            exited.lastError != null -> "The command stopped with an error. Its output is kept above. The last error was:"
            else -> "The command stopped with an error. Its output is kept above."
        }
        Text(text = body, style = TerminalText.panelBody, color = colors.foreground, modifier = Modifier.padding(top = 8.dp, bottom = 4.dp))
        if (failed && exited.lastError != null) {
            val box = RoundedCornerShape(9.dp)
            Text(
                text = exited.lastError,
                style = TerminalText.boxMono,
                color = colors.destructive,
                modifier = Modifier
                    .padding(top = 6.dp, bottom = 6.dp)
                    .fillMaxWidth()
                    .background(colors.background, box)
                    .border(TroupeHairline.Thin, colors.border, box)
                    .padding(horizontal = 10.dp, vertical = 7.dp),
            )
        }
        Column(Modifier.padding(top = 8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            if (!readOnly) {
                TroupeButton(
                    text = TerminalLabels.RESTART,
                    onClick = onRestart,
                    leadingIcon = TroupeIcons.RotateCcw,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
            TroupeButton(
                text = "Close",
                onClick = onClose,
                variant = TroupeButtonVariant.Ghost,
                modifier = Modifier.fillMaxWidth(),
            )
        }
    }
}

/** For previews: the text a selection copies, as the menu's Copy sends it. */
internal fun TerminalSessionUiState.copied(selection: TerminalSelection): String = selectionText(lines, selection)

/** The drawn rows a state holds, for tests that check what the output node reports. */
internal fun List<ScreenLine>.reported(): String = outputText(this, size)
