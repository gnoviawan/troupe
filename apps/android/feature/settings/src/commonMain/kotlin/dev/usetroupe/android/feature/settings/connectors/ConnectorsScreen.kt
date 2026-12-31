package dev.usetroupe.android.feature.settings.connectors

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.data.connectors.ConnectorStatus
import dev.usetroupe.android.core.design.ConnectorLogo
import dev.usetroupe.android.core.design.HeaderAction
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.RowTile
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeColors
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeSwitch
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.largeText
import dev.usetroupe.android.core.design.narrowPhone
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.visible
import dev.usetroupe.android.feature.settings.ComputerLead
import dev.usetroupe.android.feature.settings.ComputerStatus
import dev.usetroupe.android.feature.settings.SettingsListFrame
import dev.usetroupe.android.feature.settings.WatchOnlyCard
import dev.usetroupe.android.feature.settings.connectors.ConnectorsCopy.of

/** Settings, Connectors: every connector of the computer with its switch, and the way to add one. */
@Composable
fun ConnectorsScreen(
    state: ConnectorsUi,
    onBack: () -> Unit,
    onOpen: (id: String) -> Unit,
    onAdd: () -> Unit,
    onAskForAccess: () -> Unit,
    onEvent: (ConnectorsEvent) -> Unit,
) {
    val computer = state.computer
    val watch = computer?.watch
    val list = state.list
    SettingsListFrame(
        ConnectorsCopy.TITLE,
        onBack,
        actions = { if (watch == null) HeaderAction(TroupeIcons.Plus, ConnectorsCopy.ADD_TITLE, onAdd, enabled = state.canChange) },
    ) {
        val none = (list as? ConnectorListUi.Ready)?.rows?.isEmpty() == true
        if (computer != null && !(none && state.canChange)) item(key = "lead") { ComputerLead(computer, ConnectorsCopy.LEAD.takeUnless { none }) }
        if (watch != null) item(key = "watch") { WatchOnlyCard(watch, onAskForAccess) }
        when (list) {
            ConnectorListUi.Loading, ConnectorListUi.Unreadable -> item(key = "unknown") { WhyUnknown(state) }
            is ConnectorListUi.Ready -> {
                items(list.rows, key = { "c:${it.id}" }) { ConnectorRow(it, state.canChange, { onOpen(it.id) }, onEvent) }
                when {
                    none -> item(key = "none") { NoConnectors(computer?.name, onAdd.takeIf { watch == null }, state.canChange) }
                    watch == null -> item(key = "add") { SheetRow(ConnectorsCopy.ADD_TITLE, leading = { AddMark() }, enabled = state.canChange, onClick = onAdd) }
                }
            }
        }
    }
}

/** The page of one connector while the computer's list is not known: the way back, and why it is empty. */
@Composable
fun ConnectorUnknownScreen(state: ConnectorsUi, onBack: () -> Unit) = SettingsListFrame(ConnectorsCopy.TITLE, onBack) { item { WhyUnknown(state) } }

@Composable
private fun WhyUnknown(state: ConnectorsUi) {
    val computer = state.computer
    when {
        state.list == ConnectorListUi.Unreadable -> RowNote(ConnectorsCopy.UNREADABLE.of(computer?.name))
        computer?.status == ComputerStatus.Offline -> RowNote(ConnectorsCopy.AWAY.of(computer.name))
        computer != null -> Coming(ConnectorsCopy.LOADING, ConnectorsCopy.WAITS.of(computer.name))
    }
}

/** A plus that stands where the logos stand. */
@Composable
private fun AddMark() = Box(Modifier.size(32.dp), contentAlignment = Alignment.Center) {
    Icon(TroupeIcons.Plus, contentDescription = null, tint = TroupeTheme.colors.secondaryForeground, modifier = Modifier.size(20.dp))
}

@Composable
private fun ConnectorRow(row: SettingsConnector, canChange: Boolean, onOpen: () -> Unit, onEvent: (ConnectorsEvent) -> Unit) {
    val colors = TroupeTheme.colors
    // The page has the button too, and there it has the room that large text and a narrow phone need.
    val repair = canChange && !largeText() && !narrowPhone()
    SheetRow(
        title = visible(row.name),
        subtitle = statusLine(row, colors) ?: visible(row.address).let { if (largeText()) breaksAtDots(it) else it },
        leading = { RowTile { ConnectorLogo(row.logo, 17.dp) } },
        end = {
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                if (repair) RepairButton(row, onEvent)
                TroupeSwitch(row.on, { onEvent(ConnectorsEvent.Switch(row.id, it)) }, "Use ${row.name}", enabled = canChange)
            }
        },
        onClick = onOpen,
        modifier = Modifier.heightIn(min = 56.dp).testTag("connector-${row.name}"),
    )
}

/** An address is one long word. It may go on in the next line behind a dot, and not in the middle of a name. */
private fun breaksAtDots(address: String): String = address.replace(".", ".\u200B")

/** What is wrong with a connector that is on; null when there is nothing to say. */
private fun statusLine(row: SettingsConnector, colors: TroupeColors): CharSequence? = when (row.status) {
    ConnectorStatus.SignInNeeded -> buildAnnotatedString { withStyle(SpanStyle(color = colors.warning)) { append("Needs sign-in") } }
    ConnectorStatus.Unreachable -> buildAnnotatedString { withStyle(SpanStyle(color = colors.destructive)) { append("Unreachable") } }
    else -> null
}

/** "Sign in" or "Try again", when that helps. */
@Composable
internal fun RepairButton(row: SettingsConnector, onEvent: (ConnectorsEvent) -> Unit, variant: TroupeButtonVariant = TroupeButtonVariant.Secondary) {
    val busy = row.signIn == SignInStep.Opening || row.signIn == SignInStep.Finishing
    when (row.status) {
        ConnectorStatus.SignInNeeded -> if (!row.isCommand) {
            TroupeButton(
                text = when (row.signIn) {
                    SignInStep.Opening -> ConnectorsCopy.OPENING
                    SignInStep.Finishing -> ConnectorsCopy.FINISHING
                    else -> ConnectorsCopy.SIGN_IN
                },
                onClick = { onEvent(ConnectorsEvent.SignIn(row.id)) },
                enabled = !busy,
                variant = variant,
                size = TroupeButtonSize.PhoneSmall,
                modifier = Modifier.semantics { contentDescription = "Sign in to ${row.name}" },
            )
        }
        ConnectorStatus.Unreachable -> TroupeButton(
            text = ConnectorsCopy.TRY_AGAIN,
            onClick = { onEvent(ConnectorsEvent.TryAgain(row.id)) },
            variant = TroupeButtonVariant.Secondary,
            size = TroupeButtonSize.PhoneSmall,
            modifier = Modifier.semantics { contentDescription = "Try ${row.name} again" },
        )
        else -> Unit
    }
}

@Composable
private fun NoConnectors(computer: String?, onAdd: (() -> Unit)?, canChange: Boolean) {
    val type = TroupeTheme.typography
    val colors = TroupeTheme.colors
    Column(
        Modifier.fillMaxWidth().padding(start = 40.dp, end = 40.dp, top = 120.dp, bottom = 24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(ConnectorsCopy.NONE, style = type.listTitle, color = colors.foreground, textAlign = TextAlign.Center)
        if (onAdd == null) return@Column
        Text(
            ConnectorsCopy.NONE_HOW.of(computer),
            style = type.sheetRowTitle,
            color = colors.mutedForeground,
            textAlign = TextAlign.Center,
            modifier = Modifier.padding(top = 5.dp, bottom = 18.dp),
        )
        TroupeButton(ConnectorsCopy.ADD_TITLE, onAdd, enabled = canChange, size = TroupeButtonSize.Phone, modifier = Modifier.testTag("connectors-add-first"))
    }
}
