package dev.usetroupe.android.nav

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import dev.usetroupe.android.feature.settings.accounts.AccountsScreen
import dev.usetroupe.android.feature.settings.agents.AgentsScreen
import dev.usetroupe.android.feature.settings.agents.SecretActions
import dev.usetroupe.android.feature.settings.subagents.SubagentsScreen
import dev.usetroupe.android.ui.AccountsViewModel
import dev.usetroupe.android.ui.AgentsViewModel
import dev.usetroupe.android.ui.SubagentsViewModel

@Composable
internal fun AgentsPage(app: NavScope) {
    val agents = viewModel { AgentsViewModel(app.vms.settings.workspace, app.vms.settings.computer) }
    val state by agents.state.collectAsStateWithLifecycle()
    AgentsScreen(
        state,
        onBack = app.nav::pop,
        onOpenAccounts = { app.nav.push(SettingsRoute.Accounts) },
        onAskForAccess = { askForAccess(app) },
        secrets = secretActions(app),
        onEvent = agents::onEvent,
    )
}

@Composable
internal fun AccountsPage(app: NavScope) {
    val accounts = viewModel { AccountsViewModel(app.vms.settings.workspace, app.vms.settings.computer) }
    OnOpened(accounts::onOpened)
    val state by accounts.state.collectAsStateWithLifecycle()
    AccountsScreen(
        state,
        onBack = app.nav::pop,
        onAskForAccess = { askForAccess(app) },
        onOpenUrl = app.openUrl,
        secrets = secretActions(app),
        onEvent = accounts::onEvent,
    )
}

@Composable
internal fun SubagentsPage(app: NavScope) {
    val subagents = viewModel { SubagentsViewModel(app.vms.settings.workspace, app.vms.settings.computer) }
    OnOpened(subagents::onOpened)
    val state by subagents.state.collectAsStateWithLifecycle()
    SubagentsScreen(state, onBack = app.nav::pop, onAskForAccess = { askForAccess(app) }, onEvent = subagents::onEvent)
}

/** Once for each time the page is opened: a rotation is still the same visit. */
@Composable
private fun OnOpened(tell: () -> Unit) = OnShown { again -> if (!again) tell() }

/** When the page comes on the screen. `again` is true after a rotation, or when Android ended the app: still the same visit. */
@Composable
internal fun OnShown(vararg keys: Any?, tell: (again: Boolean) -> Unit) {
    var shown by rememberSaveable(*keys) { mutableStateOf(false) }
    LaunchedEffect(*keys) {
        tell(shown)
        shown = true
    }
}

@Composable
private fun secretActions(app: NavScope) = remember(app) { SecretActions(open = app.openUrl, copy = { app.copy(it, secret = true) }) }
