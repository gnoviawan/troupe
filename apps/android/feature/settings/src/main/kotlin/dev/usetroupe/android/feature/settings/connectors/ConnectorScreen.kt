package dev.usetroupe.android.feature.settings.connectors

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.data.connectors.ConnectorStatus
import dev.usetroupe.android.core.data.connectors.ConnectorTool
import dev.usetroupe.android.core.design.AgentLogo
import dev.usetroupe.android.core.design.ConnectorLogo
import dev.usetroupe.android.core.design.LocalTextEdge
import dev.usetroupe.android.core.design.RowDivider
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.commandToRead
import dev.usetroupe.android.core.design.hairlineTop
import dev.usetroupe.android.core.design.sheet.ReviewFact
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.SheetSwitchRow
import dev.usetroupe.android.core.design.visible
import dev.usetroupe.android.feature.settings.SettingsPageFrame
import dev.usetroupe.android.feature.settings.WatchOnlyCard
import dev.usetroupe.android.feature.settings.connectors.ConnectorsCopy.of

/** The logos of agents a row has room for. */
private const val AGENT_LOGOS = 4

/** The tools that show before "more". */
private const val TOOLS_SHOWN = 8

/** One connector: whether chats use it, which agents can, where it points and what it can do. */
@Composable
fun ConnectorScreen(
    state: ConnectorsUi,
    connector: SettingsConnector,
    onBack: () -> Unit,
    onEdit: () -> Unit,
    onAskForAccess: () -> Unit,
    /** Reads the clipboard; null when it holds no text. */
    onPaste: () -> String?,
    onEvent: (ConnectorsEvent) -> Unit,
) {
    val computer = state.computer
    val watch = computer?.watch
    val waiting = connector.signIn == SignInStep.InBrowser
    SettingsPageFrame(
        visible(connector.name),
        onBack,
        footer = if (waiting) ({ PasteLine { onPaste()?.let { onEvent(ConnectorsEvent.PasteAddress(it)) } } }) else null,
    ) {
        ConnectorHead(connector)
        WatchOnlyCard(watch, onAskForAccess)
        StatusCard(connector, state.canChange, onEvent)
        SheetSwitchRow(
            ConnectorsCopy.USE,
            connector.on,
            { onEvent(ConnectorsEvent.Switch(connector.id, it)) },
            subtitle = ConnectorsCopy.USE_WHEN,
            enabled = state.canChange,
        )
        WorksWithRow(connector)
        if (connector.isCommand) {
            ReviewFact(ConnectorsCopy.COMMAND.of(computer?.name), commandToRead(connector.command.joinToString("\n")), code = true)
            RowNote(ConnectorsCopy.COMMAND_HOW.of(computer?.name))
        } else {
            if (watch == null) SheetRow(ConnectorsCopy.ADDRESS, chevron = true, enabled = state.canChange, onClick = onEdit)
            if (state.saysNothing && watch == null) RowNote(ConnectorsCopy.TOO_OLD.of(computer?.name))
        }
        (connector.status as? ConnectorStatus.Works)?.let { Tools(it.tools) }
        if (watch == null) {
            RowDivider(Modifier.padding(top = 6.dp))
            SheetRow(ConnectorsCopy.REMOVE, danger = true, enabled = state.canChange, onClick = { onEvent(ConnectorsEvent.Remove(connector.id)) })
        }
    }
}

@Composable
private fun ConnectorHead(connector: SettingsConnector) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    Row(
        Modifier
            .fillMaxWidth()
            .padding(start = LocalTextEdge.current, top = 6.dp, end = LocalTextEdge.current, bottom = 14.dp)
            .semantics(mergeDescendants = true) {},
        horizontalArrangement = Arrangement.spacedBy(14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(52.dp).background(colors.muted, RoundedCornerShape(15.dp)), contentAlignment = Alignment.Center) {
            ConnectorLogo(connector.logo, 27.dp)
        }
        Column(Modifier.weight(1f)) {
            Text(visible(connector.name), style = type.sheetHeading, color = colors.foreground, modifier = Modifier.semantics { heading() })
            Text(visible(connector.address), style = type.listSecond, color = colors.mutedForeground)
        }
    }
}

@Composable
private fun StatusCard(connector: SettingsConnector, canChange: Boolean, onEvent: (ConnectorsEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val repair: (@Composable () -> Unit)? = if (canChange) ({ RepairButton(connector, onEvent, TroupeButtonVariant.Primary) }) else null
    when (connector.status) {
        ConnectorStatus.SignInNeeded -> StateCard(
            TroupeIcons.KeyRound,
            colors.warning,
            when (connector.signIn) {
                SignInStep.InBrowser -> ConnectorsCopy.IN_BROWSER
                SignInStep.Finishing -> ConnectorsCopy.BROWSER_DONE
                else -> ConnectorsCopy.WANTS_SIGN_IN.of(visible(connector.name))
            },
            button = repair,
        )
        ConnectorStatus.Unreachable -> StateCard(TroupeIcons.AlertCircle, colors.destructive, "Unreachable", button = repair)
        else -> Unit
    }
}

@Composable
private fun WorksWithRow(connector: SettingsConnector) {
    val works = connector.works
    val names = works.agents.joinToString { it.name }
    val second = when {
        works.not.isNotEmpty() -> "Not supported by ${works.not.joinToString()}"
        works.everyone -> "Every agent"
        works.agents.isEmpty() -> "Agents say so when they start"
        else -> names
    }
    SheetRow(
        ConnectorsCopy.WORKS_WITH,
        subtitle = second,
        end = {
            Row(Modifier.clearAndSetSemantics {}, horizontalArrangement = Arrangement.spacedBy(7.dp), verticalAlignment = Alignment.CenterVertically) {
                works.agents.take(AGENT_LOGOS).forEach { agent -> AgentLogo(agent.logo, 17.dp) {} }
            }
        },
    )
}

@Composable
private fun Tools(tools: List<ConnectorTool>) {
    if (tools.isEmpty()) return
    var all by rememberSaveable { mutableStateOf(false) }
    val shown = if (all) tools else tools.take(TOOLS_SHOWN)
    SectionLabel(ConnectorsCopy.TOOLS, count = tools.size)
    shown.forEach { tool ->
        Text(
            visible(tool.name),
            style = TroupeTheme.typography.command,
            color = TroupeTheme.colors.secondaryForeground,
            modifier = Modifier.fillMaxWidth().padding(horizontal = LocalTextEdge.current, vertical = 5.dp),
        )
    }
    val left = tools.size - shown.size
    if (left > 0) SheetRow("$left more", onClick = { all = true })
}

/** The way back from a page in the browser that the phone did not hear. */
@Composable
private fun PasteLine(onPaste: () -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .hairlineTop(colors.border)
            .heightIn(min = 64.dp)
            .padding(start = 24.dp, end = 20.dp, top = 10.dp, bottom = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(ConnectorsCopy.PASTE_HOW, style = TroupeTheme.typography.listSecond, color = colors.mutedForeground, modifier = Modifier.weight(1f))
        TroupeButton(
            ConnectorsCopy.PASTE,
            onPaste,
            variant = TroupeButtonVariant.Secondary,
            size = TroupeButtonSize.PhoneSmall,
            modifier = Modifier.testTag("connector-paste"),
        )
    }
}
