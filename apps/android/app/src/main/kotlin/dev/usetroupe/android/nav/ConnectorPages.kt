package dev.usetroupe.android.nav

import android.content.ClipboardManager
import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import dev.usetroupe.android.feature.settings.connectors.AddLinkScreen
import dev.usetroupe.android.feature.settings.connectors.CatalogScreen
import dev.usetroupe.android.feature.settings.connectors.ConnectorListUi
import dev.usetroupe.android.feature.settings.connectors.ConnectorScreen
import dev.usetroupe.android.feature.settings.connectors.ConnectorUnknownScreen
import dev.usetroupe.android.feature.settings.connectors.ConnectorsEvent
import dev.usetroupe.android.feature.settings.connectors.ConnectorsScreen
import dev.usetroupe.android.feature.settings.connectors.EditConnectorScreen
import dev.usetroupe.android.feature.settings.connectors.SettingsConnector
import dev.usetroupe.android.ui.ConnectorCatalogViewModel
import dev.usetroupe.android.ui.ConnectorPagesViewModel

@Composable
private fun pages(app: NavScope): ConnectorPagesViewModel = viewModel { ConnectorPagesViewModel(app.vms.settings.workspace, app.vms.settings.computer, app.vms.connectors) }

@Composable
internal fun ConnectorsPage(app: NavScope) {
    val pages = pages(app)
    val state by pages.state.collectAsStateWithLifecycle()
    LaunchedEffect(pages) { pages.whileShown() }
    ConnectorsScreen(
        state,
        onBack = app.nav::pop,
        onOpen = { app.nav.push(SettingsRoute.Connector(it)) },
        onAdd = { app.nav.push(SettingsRoute.ConnectorCatalog) },
        onAskForAccess = { askForAccess(app) },
        onEvent = pages::onEvent,
    )
}

@Composable
internal fun ConnectorPage(app: NavScope, id: String) {
    val pages = pages(app)
    val state by pages.state.collectAsStateWithLifecycle()
    LaunchedEffect(pages) { pages.whileShown() }
    OfConnector(app, pages, id) { connector ->
        ConnectorScreen(
            state,
            connector,
            onBack = app.nav::pop,
            onEdit = { app.nav.push(SettingsRoute.ConnectorAddress(id)) },
            onAskForAccess = { askForAccess(app) },
            onPaste = { app.context.pastedText() },
            onEvent = { event ->
                pages.onEvent(event)
                if (event is ConnectorsEvent.Remove) app.nav.pop()
            },
        )
    }
}

@Composable
internal fun ConnectorAddressPage(app: NavScope, id: String) {
    val pages = pages(app)
    val state by pages.state.collectAsStateWithLifecycle()
    val form by pages.form.collectAsStateWithLifecycle()
    var opened by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(pages) { pages.saved.collect { app.nav.edit { stack -> stack.filterNot { it == SettingsRoute.ConnectorAddress(id) } } } }
    FormEndsWithPage(app, pages, SettingsRoute.ConnectorAddress(id), id)
    OfConnector(app, pages, id) {
        // A new process has the page but not what was typed.
        LaunchedEffect(Unit) {
            if (!opened || form.id != id) pages.startEdit(id)
            opened = true
        }
        if (form.id == id) EditConnectorScreen(state.computer, form, onBack = app.nav::pop, onAskForAccess = { askForAccess(app) }, onEvent = pages::onForm)
    }
}

/** What was typed goes once [route] has left the stack, not while the phone turns or another page lies over it. */
@Composable
private fun FormEndsWithPage(app: NavScope, pages: ConnectorPagesViewModel, route: Route, id: String?) = DisposableEffect(pages, route) {
    onDispose { if (app.nav.tabs.stacks.values.none { route in it }) pages.leaveForm(id) }
}

/** Shows [page] of connector [id]; leaves when another device removed it, or another computer is in use now. */
@Composable
private fun OfConnector(app: NavScope, pages: ConnectorPagesViewModel, id: String, page: @Composable (SettingsConnector) -> Unit) {
    val state by pages.state.collectAsStateWithLifecycle()
    val connector = state.rows.firstOrNull { it.id == id }
    if (connector != null) {
        page(connector)
    } else if (state.list is ConnectorListUi.Ready) {
        LaunchedEffect(Unit) { app.nav.edit { stack -> stack.filterNot { it == SettingsRoute.Connector(id) || it == SettingsRoute.ConnectorAddress(id) } } }
    } else {
        ConnectorUnknownScreen(state, onBack = app.nav::pop)
    }
}

@Composable
internal fun ConnectorCatalogPage(app: NavScope) {
    val catalog = viewModel { ConnectorCatalogViewModel(app.vms.settings.workspace, app.vms.settings.computer, app.vms.connectors) }
    val state by catalog.state.collectAsStateWithLifecycle()
    var opened by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(catalog) {
        if (!opened) catalog.onOpened()
        opened = true
        catalog.whileShown()
    }
    CatalogScreen(
        state,
        onBack = app.nav::pop,
        onAddLink = { app.nav.push(SettingsRoute.ConnectorLink) },
        onAskForAccess = { askForAccess(app) },
        onEvent = catalog::onEvent,
    )
}

@Composable
internal fun ConnectorLinkPage(app: NavScope) {
    val pages = pages(app)
    val state by pages.state.collectAsStateWithLifecycle()
    val form by pages.form.collectAsStateWithLifecycle()
    var opened by rememberSaveable { mutableStateOf(false) }
    // Also after a new process, and on the next computer: what was typed for the last one is gone.
    LaunchedEffect(pages, state.computer?.id) {
        if (!opened || !pages.typesLink) pages.startLink()
        opened = true
        // The way here is done too.
        pages.saved.collect { app.nav.edit { stack -> stack.filterNot { it == SettingsRoute.ConnectorLink || it == SettingsRoute.ConnectorCatalog } } }
    }
    FormEndsWithPage(app, pages, SettingsRoute.ConnectorLink, id = null)
    AddLinkScreen(state.computer, form, onBack = app.nav::pop, onAskForAccess = { askForAccess(app) }, onEvent = pages::onForm)
}

/** The text in the clipboard. Read only on a tap: the system tells the person that it was. */
private fun Context.pastedText(): String? =
    getSystemService(ClipboardManager::class.java)?.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(this)?.toString()?.takeIf { it.isNotBlank() }
