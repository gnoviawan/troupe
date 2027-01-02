package dev.usetroupe.android.feature.chat.connectors

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.ConnectorLogo
import dev.usetroupe.android.core.design.LocalRowEnd
import dev.usetroupe.android.core.design.LocalTextEdge
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.RowTile
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeColors
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.largeText
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.SheetSwitchRow
import dev.usetroupe.android.feature.chat.composer.ChangesRequest
import dev.usetroupe.android.feature.chat.composer.ViewOnlyCard
import dev.usetroupe.android.feature.chat.composer.spacedCode

/** The most logos the row in the plus menu shows. */
private const val ROW_LOGOS = 3

/** "Connectors" in the plus menu: the logos of the ones that are on and how many. */
@Composable
internal fun ConnectorsRow(state: ConnectorsUiState, enabled: Boolean, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val inUse = state.inUse
    SheetRow(
        title = "Connectors",
        icon = TroupeIcons.Plug,
        chevron = true,
        enabled = enabled,
        onClick = onClick,
        modifier = Modifier.testTag("attach-connectors"),
        end = {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                inUse.take(ROW_LOGOS).forEach { key(it.id) { ConnectorLogo(it.logo, 15.dp, tint = colors.mutedForeground) } }
                state.summary?.let { Text(it, style = TroupeTheme.typography.listSecond, color = colors.mutedForeground) }
            }
        },
    )
}

private val ConnectorsUiState.summary: String?
    get() = when (list) {
        ConnectorListUi.Loading -> null
        ConnectorListUi.Unreadable -> "Couldn't load"
        is ConnectorListUi.Ready -> if (rows.isEmpty()) "None yet" else "${inUse.size} on"
    }

/** Every connector with its switch, how it does and what repairs it, then what a change counts for. */
@Composable
internal fun ConnectorsPage(state: ConnectorsUiState, computer: String, enabled: Boolean, onEvent: (ConnectorEvent) -> Unit) {
    val movable = enabled && state.viewOnly == null
    when (state.list) {
        ConnectorListUi.Loading -> return RowNote("Loading…", Modifier.semantics { contentDescription = "Loading connectors" })
        ConnectorListUi.Unreadable -> return RowNote("This app cannot read the connector list of $computer. Update the app, or change it on $computer.")
        is ConnectorListUi.Ready -> Unit
    }
    if (state.rows.isEmpty()) RowNote("No connectors yet. Add one and every agent on $computer can use it.")
    state.rows.forEach { row -> key(row.id) { ConnectorRow(row, movable, state.viewOnly == null, onEvent) } }
    if (state.viewOnly == null) {
        SheetRow(
            "Add a connector",
            // As wide as the tiles above it, so the names stand under each other.
            leading = {
                Box(Modifier.size(32.dp), contentAlignment = Alignment.Center) {
                    val tint = if (movable) TroupeTheme.colors.secondaryForeground else TroupeTheme.colors.disabledForeground
                    Icon(TroupeIcons.Plus, contentDescription = null, tint = tint, modifier = Modifier.size(20.dp))
                }
            },
            enabled = movable,
            onClick = { onEvent(ConnectorEvent.Add) },
            modifier = Modifier.testTag("connectors-add"),
        )
    }
    when {
        state.viewOnly != null -> WatchingNote(state.viewOnly, computer, onEvent)
        state.chat is ChatConnectorsUi.Previous || state.rows.isEmpty() -> Unit
        state.chat == ChatConnectorsUi.Current -> RowNote("This chat uses the ones that are on. A change counts for every chat you start next on $computer.")
        else -> RowNote("For every chat you start next on $computer.")
    }
}

private fun signInLabel(status: ConnectorStatusUi.NeedsSignIn) = when {
    status.opening -> "Opening…"
    status.finishing -> "Finishing…"
    else -> "Sign in"
}

@Composable
private fun ConnectorRow(row: ConnectorRowUi, movable: Boolean, canRepair: Boolean, onEvent: (ConnectorEvent) -> Unit) {
    val unsupported = row.unsupportedBy
    val status = row.status.takeIf { row.on && unsupported == null }
    SheetSwitchRow(
        title = row.name,
        checked = row.on,
        onCheckedChange = { onEvent(ConnectorEvent.Switch(row.id, it)) },
        subtitle = unsupported?.let { "$it cannot use this connector." } ?: status?.let { statusLine(it, TroupeTheme.colors) },
        leading = { RowTile(Modifier.alpha(if (unsupported == null) 1f else 0.5f)) { ConnectorLogo(row.logo, 17.dp) } },
        enabled = movable,
        dimmed = unsupported != null,
        action = when {
            !canRepair -> null
            status is ConnectorStatusUi.NeedsSignIn && status.canSignIn -> {
                { Repair(signInLabel(status), "Sign in to ${row.name}", !status.opening && !status.finishing) { onEvent(ConnectorEvent.SignIn(row.id)) } }
            }
            status == ConnectorStatusUi.Unreachable -> {
                { Repair("Try again", "Try ${row.name} again") { onEvent(ConnectorEvent.TryAgain(row.id)) } }
            }
            else -> null
        },
        modifier = Modifier.heightIn(min = 56.dp).testTag("connector-${row.name}"),
    )
}

private fun statusLine(status: ConnectorStatusUi, colors: TroupeColors): AnnotatedString = buildAnnotatedString {
    val color = when (status) {
        is ConnectorStatusUi.NeedsSignIn -> colors.warning
        ConnectorStatusUi.Unreachable -> colors.destructive
        else -> colors.mutedForeground
    }
    withStyle(SpanStyle(color = color)) { append(status.words) }
    if (status is ConnectorStatusUi.NeedsSignIn && !status.canSignIn) append(". Do it on the computer.")
}

@Composable
private fun Repair(text: String, label: String, enabled: Boolean = true, onClick: () -> Unit) = TroupeButton(
    text = text,
    onClick = onClick,
    enabled = enabled,
    variant = TroupeButtonVariant.Secondary,
    size = TroupeButtonSize.PhoneSmall,
    modifier = Modifier.semantics { contentDescription = label },
)

/** Why no switch moves on a phone that can only watch, and the way to change that. */
@Composable
private fun WatchingNote(card: ViewOnlyCard, computer: String, onEvent: (ConnectorEvent) -> Unit) {
    val request = card.request
    RowNote(
        when (request) {
            is ChangesRequest.Requested -> listOfNotNull(
                "This phone can only watch. Approve it on $computer.",
                request.code?.let { "Check that it shows the code ${spacedCode(it)}." },
            ).joinToString(" ")
            is ChangesRequest.Refused -> request.reason
            else -> "This phone can only watch. Ask on $computer for permission to change this."
        },
        Modifier.semantics { liveRegion = LiveRegionMode.Polite },
    )
    val ask = when (request) {
        ChangesRequest.Available -> "Ask for access"
        ChangesRequest.Asking -> "Asking…"
        is ChangesRequest.Refused -> "Ask again".takeIf { request.canAskAgain }
        else -> null
    } ?: return
    TroupeButton(
        text = ask,
        onClick = { onEvent(ConnectorEvent.AskForAccess) },
        enabled = request != ChangesRequest.Asking,
        variant = TroupeButtonVariant.Secondary,
        size = TroupeButtonSize.PhoneSmall,
        modifier = Modifier.padding(start = LocalTextEdge.current, end = LocalRowEnd.current, top = 6.dp, bottom = 6.dp).testTag("connectors-ask"),
    )
}

/** Under the list of a chat that still runs with the connectors of before. */
@Composable
internal fun RestartFooter(restart: RestartUi, onEvent: (ConnectorEvent) -> Unit) {
    var asking by rememberSaveable { mutableStateOf(false) }
    val ready = restart as? RestartUi.Ready
    val stops = ready?.stopsBackgroundWork == true
    // Work that starts later is another question.
    LaunchedEffect(stops) { if (!stops) asking = false }
    if (stops && (asking || ready?.asks == true)) {
        val close = { event: ConnectorEvent ->
            asking = false
            onEvent(event)
        }
        Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
            FooterText("A restart stops the work this chat still does in the background.")
            ButtonRow {
                TroupeButton("Cancel", { close(ConnectorEvent.KeepChat) }, variant = TroupeButtonVariant.Secondary, size = TroupeButtonSize.Phone)
                TroupeButton(
                    text = "Restart chat",
                    onClick = { close(ConnectorEvent.RestartChat(mayStopWork = true)) },
                    size = TroupeButtonSize.Phone,
                    modifier = Modifier.testTag("connectors-restart-confirm"),
                )
            }
        }
        return
    }
    val words = when (restart) {
        is RestartUi.Ready -> KEEPS_OLD
        is RestartUi.Blocked -> "$KEEPS_OLD ${restart.reason}"
        RestartUi.Restarting -> "Restarting this chat…"
    }
    val spoken = Modifier.semantics { liveRegion = LiveRegionMode.Polite }
    val button = @Composable {
        if (restart is RestartUi.Ready) {
            TroupeButton(
                text = "Restart chat",
                onClick = { if (stops) asking = true else onEvent(ConnectorEvent.RestartChat()) },
                variant = TroupeButtonVariant.Secondary,
                size = TroupeButtonSize.PhoneSmall,
                modifier = Modifier.testTag("connectors-restart"),
            )
        }
    }
    if (largeText()) {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            FooterText(words, spoken)
            button()
        }
    } else {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            FooterText(words, spoken.weight(1f))
            button()
        }
    }
}

private const val KEEPS_OLD = "This chat keeps the old list until it restarts."

@Composable
private fun FooterText(text: String, modifier: Modifier = Modifier) =
    Text(text, style = TroupeTheme.typography.listSecond, color = TroupeTheme.colors.mutedForeground, modifier = modifier.padding(start = 4.dp))
