package dev.usetroupe.android.feature.settings.connectors

import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.ConnectorLogo
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.RowTile
import dev.usetroupe.android.core.design.SearchField
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.SwitchTrack
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.ReviewWarning
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.core.design.visible
import dev.usetroupe.android.core.model.InstallField
import dev.usetroupe.android.feature.settings.SettingsListFrame
import dev.usetroupe.android.feature.settings.WatchOnlyCard
import dev.usetroupe.android.feature.settings.connectors.ConnectorsCopy.of

/** "Add a connector": the computer's catalog, and the way to add one by its address. */
@Composable
fun CatalogScreen(state: CatalogUi, onBack: () -> Unit, onAddLink: () -> Unit, onAskForAccess: () -> Unit, onEvent: (CatalogEvent) -> Unit) {
    val computer = state.computer
    val canAdd = computer?.canChange == true
    Box(Modifier.fillMaxSize()) {
        SettingsListFrame(ConnectorsCopy.ADD_TITLE, onBack) {
            item(key = "search") {
                SearchField(state.query, { onEvent(CatalogEvent.Search(it)) }, ConnectorsCopy.SEARCH, ConnectorsCopy.SEARCH, Modifier.padding(bottom = 6.dp))
            }
            if (computer?.watch != null) item(key = "watch") { WatchOnlyCard(computer.watch, onAskForAccess) }
            item(key = "link") { SheetRow(ConnectorsCopy.WITH_LINK, icon = TroupeIcons.Link2, chevron = true, enabled = canAdd, onClick = onAddLink) }
            when (val list = state.list) {
                CatalogListUi.Loading -> if (computer != null) item(key = "coming") { Coming(ConnectorsCopy.LOADING_CATALOG, ConnectorsCopy.WAITS_CATALOG.of(computer.name)) }
                is CatalogListUi.Failed -> {
                    item(key = "failed") { RowNote(list.words) }
                    item(key = "retry") { SheetRow(ConnectorsCopy.TRY_AGAIN, onClick = { onEvent(CatalogEvent.Retry) }) }
                }
                is CatalogListUi.Ready -> {
                    rows(ConnectorsCopy.POPULAR, list.popular, canAdd, onEvent)
                    rows(ConnectorsCopy.ALL.takeIf { state.query.isBlank() }, list.items, canAdd, onEvent)
                    if (list.items.isEmpty() && list.popular.isEmpty()) {
                        item(key = "nothing") {
                            RowNote(
                                if (state.query.isBlank()) ConnectorsCopy.EMPTY_CATALOG.of(computer?.name) else ConnectorsCopy.NO_MATCH.replace("{words}", state.query.trim()),
                                Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                            )
                        }
                    }
                    // It is drawn when the end comes near: then the next page is asked for.
                    if (list.more) item(key = "more:${list.items.size}") { LaunchedEffect(Unit) { onEvent(CatalogEvent.More) } }
                }
            }
        }
        SheetHost(state.install) { InstallSheet(it, computer?.name, onEvent) }
    }
}

private fun LazyListScope.rows(label: String?, rows: List<CatalogRow>, canAdd: Boolean, onEvent: (CatalogEvent) -> Unit) {
    if (rows.isEmpty()) return
    if (label != null) item(key = "l:$label") { SectionLabel(label) }
    items(rows, key = { "$label:${it.id}" }) { Item(it, canAdd, onEvent) }
}

@Composable
private fun Item(row: CatalogRow, canAdd: Boolean, onEvent: (CatalogEvent) -> Unit) {
    val colors = TroupeTheme.colors
    SheetRow(
        title = visible(row.title),
        subtitle = buildAnnotatedString {
            append(visible(row.description))
            if (row.cannot != null) {
                if (row.description.isNotEmpty()) append("\n")
                withStyle(SpanStyle(color = colors.secondaryForeground)) { append(visible(row.cannot)) }
            }
        }.takeIf { it.isNotEmpty() },
        leading = { RowTile(Modifier.alpha(if (row.cannot == null) 1f else 0.5f)) { ConnectorLogo(row.logo, 17.dp) } },
        end = {
            when {
                row.added -> Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                    Icon(TroupeIcons.Check, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
                    Text(ConnectorsCopy.ADDED, style = TroupeTheme.typography.listSecond, color = colors.mutedForeground)
                }
                row.cannot == null && canAdd -> TroupeButton(
                    ConnectorsCopy.ADD,
                    { onEvent(CatalogEvent.Add(row.id)) },
                    variant = TroupeButtonVariant.Secondary,
                    size = TroupeButtonSize.PhoneSmall,
                    modifier = Modifier.semantics { contentDescription = "Add ${row.title}" },
                )
            }
        },
        modifier = Modifier.testTag("catalog-${row.id}"),
    )
}

@Composable
private fun InstallSheet(install: InstallUi, computer: String?, onEvent: (CatalogEvent) -> Unit) {
    val title = ConnectorsCopy.INSTALL_TITLE.replace("{name}", install.title)
    val close = { onEvent(CatalogEvent.Close) }
    if (install is InstallUi.Review) {
        val back = if (install.hasFields) ({ onEvent(CatalogEvent.Back) }) else null
        return ReviewSheet(install.review, onApprove = { onEvent(CatalogEvent.Approve) }, onDismiss = close, onBack = back)
    }
    val main: Triple<String, Boolean, CatalogEvent>? = when (install) {
        is InstallUi.Fields -> Triple(ConnectorsCopy.REVIEW, !install.busy, CatalogEvent.Review)
        is InstallUi.Failed -> if (install.again) Triple(ConnectorsCopy.TRY_AGAIN, true, CatalogEvent.StartOver) else null
        else -> null
    }
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = close,
        title = visible(title),
        bodyPadding = PaddingValues(0.dp),
        bodySpacing = 0.dp,
        footer = {
            ButtonRow {
                if (main != null) TroupeButton(main.first, { onEvent(main.third) }, enabled = main.second, size = TroupeButtonSize.Phone)
                TroupeButton(ConnectorsCopy.CANCEL, close, variant = TroupeButtonVariant.Secondary, size = TroupeButtonSize.Phone)
            }
        },
    ) {
        when (install) {
            is InstallUi.Asking -> RowNote(ConnectorsCopy.ASKING.of(computer), Modifier.semantics { liveRegion = LiveRegionMode.Polite })
            is InstallUi.Failed -> ReviewWarning(visible(install.words), Modifier.semantics { liveRegion = LiveRegionMode.Polite }, danger = true)
            is InstallUi.Fields -> {
                install.problem?.let { ReviewWarning(visible(it), Modifier.semantics { liveRegion = LiveRegionMode.Polite }, danger = true) }
                Column(Modifier.padding(FormSides).padding(bottom = 10.dp)) {
                    install.fields.forEach { field -> Field(field, install, computer) { onEvent(CatalogEvent.Type(field.id, it)) } }
                }
            }
            is InstallUi.Review -> Unit
        }
    }
}

@Composable
private fun Field(field: InstallField, install: InstallUi.Fields, computer: String?, onText: (String) -> Unit) {
    val value = install.values[field.id]
    val label = visible(if (field.isRequired || field.format == "boolean") field.label else "${field.label} (optional)")
    val about = field.description?.let(::visible)
    val problem = ConnectorsCopy.FILL_IN.takeIf { field.id in install.missing }
    val choices = field.choices
    when {
        field.format == "boolean" -> {
            val on = value == "true"
            Row(
                Modifier
                    .fillMaxWidth()
                    .heightIn(min = 52.dp)
                    .toggleable(value = on, interactionSource = null, indication = null, role = Role.Switch) { onText(it.toString()) }
                    .padding(horizontal = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(Modifier.weight(1f)) {
                    Text(label, style = TroupeTheme.typography.sheetRowTitle, color = TroupeTheme.colors.foreground)
                    if (about != null) Text(about, style = TroupeTheme.typography.meta, color = TroupeTheme.colors.mutedForeground)
                }
                SwitchTrack(on, enabled = true, remember { MutableInteractionSource() })
            }
        }
        choices != null -> {
            FieldLabel(label)
            choices.forEach { choice -> SheetRow(visible(choice), selected = choice == value, onClick = { onText(choice) }) }
            if (problem != null) FieldHelp(problem, TroupeTheme.colors.destructive)
            if (about != null) FieldHelp(about)
        }
        else -> ConnectorField(
            label = label,
            value = value,
            onValueChange = onText,
            placeholder = field.placeholder?.let(::visible),
            icon = TroupeIcons.KeyRound.takeIf { field.isSecret },
            help = listOfNotNull(about, ConnectorsCopy.SECRET_HOW.of(computer).takeIf { field.isSecret }).joinToString(" ").ifEmpty { null },
            problem = problem,
            secret = field.isSecret,
            keyboard = if (field.format == "number") KeyboardType.Decimal else KeyboardType.Text,
        )
    }
}
