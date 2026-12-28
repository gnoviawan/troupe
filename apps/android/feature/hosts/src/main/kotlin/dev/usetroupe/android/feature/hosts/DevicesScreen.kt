package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.HeaderAction
import dev.usetroupe.android.core.design.RaisedCard
import dev.usetroupe.android.core.design.RowDivider
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.Segment
import dev.usetroupe.android.core.design.SegmentOption
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupePhoneModal
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet

/**
 * Who may open this computer (mockup `s-devices`): a new device waits on top with its name and the
 * code to compare, then the devices that are in. A tap on one opens what it may do.
 */
@Composable
fun DevicesScreen(state: DevicesUiState, onEvent: (DevicesEvent) -> Unit) {
    val ready = state.body as? DevicesBody.Ready
    HostsPage(
        title = DevicesCopy.TITLE,
        onBack = { onEvent(DevicesEvent.Back) },
        actions = { if (ready != null) HeaderAction(TroupeIcons.Plus, DevicesCopy.ADD, { onEvent(DevicesEvent.Add) }) },
        over = {
            SheetHost(state.opened) { DeviceSheet(it, state, onEvent) }
            SheetHost(state.confirm) { ConfirmModal(it, state, onEvent) }
        },
    ) {
        ComputerLead(state.computer, state.connected, DevicesCopy.LEAD)
        if (state.error != null && state.opened == null) PageError(state.error)
        if (state.cameIn != null) RowNote(DevicesCopy.cameIn(state.cameIn), Modifier.semantics { liveRegion = LiveRegionMode.Polite })
        when (val body = state.body) {
            DevicesBody.Loading -> Box(Modifier.padding(start = TroupeLayout.TextEdge, top = 12.dp)) { TroupeSpinner(size = 16.dp) }
            is DevicesBody.Note -> RowNote(body.text)
            is DevicesBody.Ready -> {
                body.asks.forEach { AskCard(it, state.changesAllowed, onEvent) }
                body.devices.forEach { DeviceRow(it) { onEvent(DevicesEvent.Open(it.id)) } }
            }
        }
    }
}

@Composable
private fun PageError(text: String) = FormError(text, Modifier.padding(start = TroupeLayout.TextEdge, end = TroupeLayout.TextEdge, bottom = 8.dp))

@Composable
private fun DeviceRow(device: DeviceRowUi, onClick: () -> Unit) {
    SheetRow(
        title = device.title,
        subtitle = if (device.oldLink) DevicesCopy.OLD_LINK else device.may.word,
        icon = device.kind.icon,
        value = device.seenLabel,
        onClick = onClick,
    )
}

internal val DeviceRowUi.title: String get() = if (thisPhone) DevicesCopy.THIS_PHONE else name

private val DeviceKind.icon: ImageVector
    get() = when (this) {
        DeviceKind.Phone -> TroupeIcons.Smartphone
        DeviceKind.Computer -> TroupeIcons.Monitor
        DeviceKind.Browser -> TroupeIcons.Globe
    }

/** Name, then code, then what it may do, then the buttons: nothing can be pressed before it is read. */
@Composable
private fun AskCard(ask: DeviceAskUi, changesAllowed: Boolean, onEvent: (DevicesEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    RaisedCard(Modifier.padding(top = 6.dp, bottom = 10.dp)) {
        Column(Modifier.padding(start = 14.dp, top = 13.dp, end = 14.dp, bottom = 12.dp)) {
            Column(Modifier.padding(horizontal = 6.dp)) {
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Box(Modifier.weight(1f).alignByBaseline()) {
                        Box(
                            Modifier
                                .offset(x = (-13).dp, y = 7.dp)
                                .size(7.dp)
                                .background(colors.warning, TroupeRadii.Full)
                                .semantics { contentDescription = DevicesCopy.NEEDS_ANSWER },
                        )
                        Text(
                            ask.name,
                            style = type.listTitle.copy(fontWeight = FontWeight.SemiBold),
                            color = colors.foreground,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.semantics { heading() },
                        )
                    }
                    Text(ask.askedLabel, style = type.meta, color = colors.mutedForeground, maxLines = 1, modifier = Modifier.alignByBaseline())
                }
                Text(ask.question, style = type.listSecond, color = colors.mutedForeground)
                CodePart(ask, onEvent)
            }
            if (!ask.wantsChanges) {
                Segment(
                    options = DeviceMay.entries.map { SegmentOption(it, it.word) },
                    selected = ask.may,
                    onSelect = { onEvent(DevicesEvent.PickMay(ask.id, it)) },
                    label = DevicesCopy.WHAT_IT_MAY_DO,
                    enabled = changesAllowed && !ask.busy,
                    modifier = Modifier.padding(bottom = 12.dp),
                )
            }
            if (!changesAllowed) {
                Text(DevicesCopy.COMPUTER_VIEW_ONLY, style = type.meta, color = colors.mutedForeground, modifier = Modifier.padding(start = 6.dp, end = 6.dp, bottom = 12.dp))
            }
            ButtonRow {
                TroupeButton(
                    text = if (ask.wantsChanges) DevicesCopy.MAKE_CHANGES else DevicesCopy.APPROVE,
                    onClick = { onEvent(DevicesEvent.Approve(ask.id)) },
                    size = TroupeButtonSize.Phone,
                    enabled = !ask.busy && ask.answerCode != null && (changesAllowed || !ask.wantsChanges),
                )
                TroupeButton(
                    text = if (ask.wantsChanges) DevicesCopy.KEEP_VIEW_ONLY else DevicesCopy.REJECT,
                    onClick = { onEvent(DevicesEvent.Reject(ask.id)) },
                    size = TroupeButtonSize.Phone,
                    variant = TroupeButtonVariant.Secondary,
                    enabled = !ask.busy,
                )
            }
        }
    }
}

private val DeviceAskUi.question: String
    get() = when {
        code != null -> if (wantsChanges) DevicesCopy.WANTS_CHANGES else DevicesCopy.WANTS_IN
        else -> if (wantsChanges) DevicesCopy.WANTS_CHANGES_TYPE else DevicesCopy.WANTS_IN_TYPE
    }

@Composable
private fun CodePart(ask: DeviceAskUi, onEvent: (DevicesEvent) -> Unit) {
    if (ask.code != null) {
        BigCode(ask.code, Modifier.padding(top = 8.dp, bottom = 12.dp))
        return
    }
    // The field keeps its own text: an answer of the model that comes late would mix up fast digits.
    var typed by rememberSaveable(ask.id) { mutableStateOf(ask.typed) }
    LaunchedEffect(ask.wrongCode) { if (ask.wrongCode) typed = ask.typed }
    // The page outlives its model when Android ends the app, and a failed answer clears the model's
    // text: the digits on the screen are the ones Approve sends.
    LaunchedEffect(ask.id, ask.busy) { if (!ask.busy && !ask.wrongCode && typed != ask.typed) onEvent(DevicesEvent.TypeCode(ask.id, typed)) }
    Column(Modifier.padding(top = 10.dp, bottom = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        HostsTextField(
            value = typed,
            onValueChange = {
                typed = it.filter(Char::isDigit).take(DeviceAskUi.CODE_LENGTH)
                onEvent(DevicesEvent.TypeCode(ask.id, typed))
            },
            label = DevicesCopy.answerFor(ask.name),
            placeholder = DevicesCopy.CODE_FIELD,
            enabled = !ask.busy,
            keyboardType = KeyboardType.Number,
        )
        if (ask.wrongCode) FormError(DevicesCopy.WRONG_CODE)
    }
}

/** `482 913`; a screen reader says the digits one by one. */
@Composable
internal fun BigCode(code: String, modifier: Modifier = Modifier) {
    Text(
        text = HostsLogic.formatApprovalCode(code),
        style = TroupeTheme.typography.numeric.copy(fontSize = 28.sp, lineHeight = 36.sp, fontWeight = FontWeight.SemiBold, letterSpacing = 2.sp),
        color = TroupeTheme.colors.foreground,
        modifier = modifier.semantics { contentDescription = code.toList().joinToString(" ") },
    )
}

@Composable
private fun DeviceSheet(device: DeviceRowUi, state: DevicesUiState, onEvent: (DevicesEvent) -> Unit) {
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(DevicesEvent.CloseDevice) },
        title = device.title,
        bodyPadding = PaddingValues(bottom = 8.dp),
        bodySpacing = 0.dp,
    ) {
        if (state.error != null) FormError(state.error, Modifier.padding(horizontal = 24.dp, vertical = 4.dp))
        if (device.oldLink) RowNote(DevicesCopy.OLD_LINK_DETAIL) else MayRows(device, state, onEvent)
        SheetRow(DevicesCopy.LAST_SEEN, value = device.seenLabel)
        RowDivider()
        SheetRow(DevicesCopy.REMOVE, icon = TroupeIcons.Trash2, danger = true, enabled = !state.busy, onClick = { onEvent(DevicesEvent.Remove) })
    }
}

@Composable
private fun ColumnScope.MayRows(device: DeviceRowUi, state: DevicesUiState, onEvent: (DevicesEvent) -> Unit) {
    SectionLabel(DevicesCopy.WHAT_IT_MAY_DO, top = 4.dp)
    SheetRow(
        title = DeviceMay.ViewOnly.word,
        subtitle = DevicesCopy.VIEW_ONLY_DETAIL,
        selected = device.may == DeviceMay.ViewOnly,
        enabled = !state.busy && state.accessLocked == null,
        onClick = { onEvent(DevicesEvent.SetMay(DeviceMay.ViewOnly)) },
    )
    SheetRow(
        title = DeviceMay.MakeChanges.word,
        subtitle = DevicesCopy.MAKE_CHANGES_DETAIL,
        selected = device.may == DeviceMay.MakeChanges,
        enabled = state.changesAllowed && !state.busy && state.accessLocked == null,
        reason = if (state.changesAllowed) null else DevicesCopy.COMPUTER_VIEW_ONLY,
        onClick = { onEvent(DevicesEvent.SetMay(DeviceMay.MakeChanges)) },
    )
    // The answer to the change says the same words over the rows already.
    if (state.accessLocked != null && state.accessLocked != state.error) RowNote(state.accessLocked)
}

@Composable
private fun ConfirmModal(confirm: DeviceConfirm, state: DevicesUiState, onEvent: (DevicesEvent) -> Unit) {
    val computer = state.computer
    val title: String
    val message: String
    val label: String
    when (confirm) {
        is DeviceConfirm.LetIn -> {
            title = if (confirm.ask.wantsChanges) DevicesCopy.raiseTitle(confirm.ask.name) else DevicesCopy.letInTitle(confirm.ask.name)
            message = DevicesCopy.letInBody(computer)
            label = DevicesCopy.APPROVE
        }
        is DeviceConfirm.Raise -> {
            title = DevicesCopy.raiseTitle(confirm.device.name)
            message = DevicesCopy.raiseBody(computer)
            label = DevicesCopy.MAKE_CHANGES
        }
        is DeviceConfirm.LowerThisPhone -> {
            title = DevicesCopy.LOWER_TITLE
            message = DevicesCopy.lowerBody(computer)
            label = DevicesCopy.VIEW_ONLY
        }
        is DeviceConfirm.Remove -> {
            title = if (confirm.device.thisPhone) DevicesCopy.REMOVE_SELF_TITLE else DevicesCopy.removeTitle(confirm.device.name)
            message = if (confirm.device.thisPhone) DevicesCopy.removeSelfBody(computer) else DevicesCopy.removeBody(computer)
            label = DevicesCopy.REMOVE_SHORT
        }
    }
    TroupePhoneModal(
        visible = true,
        onDismissRequest = { onEvent(DevicesEvent.DismissConfirm) },
        title = title,
        message = message,
        confirmLabel = label,
        dismissLabel = DevicesCopy.CANCEL,
        destructive = confirm is DeviceConfirm.Remove || confirm is DeviceConfirm.LowerThisPhone,
        onConfirm = { onEvent(DevicesEvent.Confirm) },
        body = (confirm as? DeviceConfirm.LetIn)?.let { ask -> { LetInBody(ask) } },
    )
}

@Composable
private fun ColumnScope.LetInBody(confirm: DeviceConfirm.LetIn) {
    val type = TroupeTheme.typography
    BigCode(confirm.code, Modifier.padding(top = 6.dp))
    val may = if (confirm.ask.wantsChanges) DeviceMay.MakeChanges else confirm.ask.may
    Text(may.word, style = type.listTitle, color = TroupeTheme.colors.foreground)
    Text(
        if (may == DeviceMay.ViewOnly) DevicesCopy.VIEW_ONLY_DETAIL else DevicesCopy.MAKE_CHANGES_DETAIL,
        style = type.listSecond,
        color = TroupeTheme.colors.mutedForeground,
    )
}
