package dev.usetroupe.android.nav

import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import dev.usetroupe.android.feature.chat.composer.DictationLanguageSetting
import dev.usetroupe.android.feature.chat.connectors.ConnectorEvent
import dev.usetroupe.android.feature.settings.AboutScreen
import dev.usetroupe.android.feature.settings.AccountScreen
import dev.usetroupe.android.feature.settings.SettingsEvent
import dev.usetroupe.android.feature.settings.SettingsLink
import dev.usetroupe.android.feature.settings.SettingsRow
import dev.usetroupe.android.feature.settings.SettingsScreen
import dev.usetroupe.android.feature.settings.accounts.ProjectAccountRows
import dev.usetroupe.android.feature.settings.accounts.ProjectAccountSheet
import dev.usetroupe.android.feature.settings.projects.ProjectNotThereYetScreen
import dev.usetroupe.android.feature.settings.projects.ProjectScreen
import dev.usetroupe.android.feature.settings.projects.ProjectsScreen
import dev.usetroupe.android.feature.settings.skills.SkillsScreen
import dev.usetroupe.android.notifications.NotificationsState
import dev.usetroupe.android.ui.AccountsMapping
import dev.usetroupe.android.ui.ComputerRowSource
import dev.usetroupe.android.ui.ConnectorsMapping
import dev.usetroupe.android.ui.DevicesMapping
import dev.usetroupe.android.ui.NotificationsMapping
import dev.usetroupe.android.ui.NotificationsRoute
import dev.usetroupe.android.ui.ProjectAccountsViewModel
import dev.usetroupe.android.ui.ProjectsViewModel
import dev.usetroupe.android.ui.SettingsMapping
import dev.usetroupe.android.ui.SettingsNav
import dev.usetroupe.android.ui.SettingsViewModel
import dev.usetroupe.android.ui.SkillsViewModel
import dev.usetroupe.android.updates.UpdatesSection
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

/**
 * Settings and its pages. A page is three lines in this file: its route in [SettingsRoute], its
 * saved form in [settingsScreens] and its screen in [SettingsPage]. A fourth, in [linkedPages], gives
 * it its row on Settings.
 */
sealed interface SettingsRoute : Route {
    data object Settings : SettingsRoute

    /** Settings › Notifications (mockup `s-notif`). */
    data object Notifications : SettingsRoute

    data object Account : SettingsRoute

    data object About : SettingsRoute

    data object Skills : SettingsRoute

    data object Projects : SettingsRoute

    data class Project(val id: String) : SettingsRoute

    /** These three open from outside Settings too: `app.nav.push(SettingsRoute.Accounts)`. */
    data object Agents : SettingsRoute

    data object Accounts : SettingsRoute

    data object Subagents : SettingsRoute

    data object Connectors : SettingsRoute

    data class Connector(val id: String) : SettingsRoute

    /** "Address and keys" of a connector. */
    data class ConnectorAddress(val id: String) : SettingsRoute

    data object ConnectorCatalog : SettingsRoute

    data object ConnectorLink : SettingsRoute
}

internal val settingsScreens = listOf(
    screen("settings", SettingsRoute.Settings),
    screen("notifications", SettingsRoute.Notifications),
    screen("settings-account", SettingsRoute.Account),
    screen("settings-about", SettingsRoute.About),
    screen("settings-skills", SettingsRoute.Skills),
    screen("settings-projects", SettingsRoute.Projects),
    screen<SettingsRoute.Project>("settings-project", { it.id }) { id -> id.takeIf { it.isNotEmpty() }?.let(SettingsRoute::Project) },
    screen("settings-agents", SettingsRoute.Agents),
    screen("settings-accounts", SettingsRoute.Accounts),
    screen("settings-subagents", SettingsRoute.Subagents),
    screen("settings-connectors", SettingsRoute.Connectors),
    screen<SettingsRoute.Connector>("settings-connector", { it.id }) { id -> id.takeIf { it.isNotEmpty() }?.let(SettingsRoute::Connector) },
    screen<SettingsRoute.ConnectorAddress>("settings-connector-address", { it.id }) { id -> id.takeIf { it.isNotEmpty() }?.let(SettingsRoute::ConnectorAddress) },
    screen("settings-connector-catalog", SettingsRoute.ConnectorCatalog),
    screen("settings-connector-link", SettingsRoute.ConnectorLink),
)

/**
 * The page behind a row of Settings; without a line here the link has no row.
 *
 * @param row what the row says for the computer in use. Null for a row of this phone, whose value
 *   is in [phoneRows]
 */
internal class LinkedPage(val route: Route, val row: ComputerRowSource? = null)

internal val linkedPages: Map<SettingsLink, LinkedPage> = mapOf(
    SettingsLink.Agents to LinkedPage(SettingsRoute.Agents, AccountsMapping.agentsRow),
    SettingsLink.Accounts to LinkedPage(SettingsRoute.Accounts, AccountsMapping.accountsRow),
    SettingsLink.Subagents to LinkedPage(SettingsRoute.Subagents, AccountsMapping.subagentsRow),
    SettingsLink.Connectors to LinkedPage(SettingsRoute.Connectors, ConnectorsMapping.settingsRow),
    SettingsLink.Skills to LinkedPage(SettingsRoute.Skills, SettingsMapping.skillsRow),
    SettingsLink.Projects to LinkedPage(SettingsRoute.Projects, SettingsMapping.projectsRow),
    SettingsLink.Devices to LinkedPage(HostsRoute.Devices, DevicesMapping.settingsRow),
    SettingsLink.Notifications to LinkedPage(SettingsRoute.Notifications),
)

/** The [linkedPages] of the computer, for the settings model. */
internal val computerRows: Map<SettingsLink, ComputerRowSource> =
    linkedPages.mapNotNull { (link, page) -> page.row?.let { link to it } }.toMap()

/** The [linkedPages] of this phone, for the settings model. */
internal fun phoneRows(notifications: Flow<NotificationsState>): Map<SettingsLink, Flow<SettingsRow?>> = mapOf(
    SettingsLink.Notifications to notifications.map { SettingsRow(NotificationsMapping.summary(it)) },
)

@Composable
internal fun SettingsPage(app: NavScope, route: SettingsRoute) {
    when (route) {
        SettingsRoute.Settings -> SettingsHome(app.vms.settings)
        SettingsRoute.Notifications -> NotificationsRoute(app.vms.notifications, onBack = app.nav::pop)
        SettingsRoute.Account -> {
            val state by app.vms.settings.state.collectAsStateWithLifecycle()
            AccountScreen(state, app.vms.settings::onEvent)
        }
        SettingsRoute.About -> {
            val state by app.vms.settings.state.collectAsStateWithLifecycle()
            AboutScreen(state, app.vms.settings::onEvent)
        }
        SettingsRoute.Skills -> {
            val skills = viewModel { SkillsViewModel(app.vms.settings.workspace, app.vms.settings.computer) }
            val state by skills.state.collectAsStateWithLifecycle()
            SkillsScreen(state, onBack = app.nav::pop, onEvent = skills::onEvent)
        }
        SettingsRoute.Projects -> {
            val projects = projectsModel(app)
            val state by projects.state.collectAsStateWithLifecycle()
            ProjectsScreen(
                state,
                onBack = app.nav::pop,
                onOpen = {
                    projects.onOpened()
                    app.nav.push(SettingsRoute.Project(it))
                },
                onAskForAccess = { askForAccess(app) },
            )
        }
        is SettingsRoute.Project -> ProjectPage(app, route.id)
        SettingsRoute.Agents -> AgentsPage(app)
        SettingsRoute.Accounts -> AccountsPage(app)
        SettingsRoute.Subagents -> SubagentsPage(app)
        SettingsRoute.Connectors -> ConnectorsPage(app)
        is SettingsRoute.Connector -> ConnectorPage(app, route.id)
        is SettingsRoute.ConnectorAddress -> ConnectorAddressPage(app, route.id)
        SettingsRoute.ConnectorCatalog -> ConnectorCatalogPage(app)
        SettingsRoute.ConnectorLink -> ConnectorLinkPage(app)
    }
}

internal fun CoroutineScope.collectSettings(app: NavScope) {
    launch {
        app.vms.settings.nav.collect { nav ->
            when (nav) {
                SettingsNav.Back -> app.nav.pop()
                // The gate moves to sign in; from the sign-in screen it already is there.
                SettingsNav.SignedOut -> app.nav.toRoot()
                SettingsNav.Computers -> app.nav.push(HostsRoute.Computers)
                SettingsNav.Account -> app.nav.push(SettingsRoute.Account)
                SettingsNav.About -> app.nav.push(SettingsRoute.About)
                is SettingsNav.Open -> linkedPages[nav.link]?.let { app.nav.push(it.route) }
                is SettingsNav.OpenUrl -> app.openUrl(nav.url)
            }
        }
    }
    launch { app.vms.settings.clipboard.collect { app.copy(it) } }
    launch { app.vms.connectors.pages.collect { app.nav.push(if (it == ConnectorEvent.Add) SettingsRoute.ConnectorCatalog else SettingsRoute.Connectors) } }
}

@Composable
private fun SettingsHome(settings: SettingsViewModel) {
    val state by settings.state.collectAsStateWithLifecycle()
    val rows by settings.rows.collectAsStateWithLifecycle()
    // Saved with the page, so a rotation or a page on top of this one is still the same visit.
    var opened by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        if (!opened) settings.onOpened()
        opened = true
    }
    SettingsScreen(state, rows, updates = { UpdatesSection() }, onEvent = settings::onEvent)
    DictationLanguageSetting(state.choosingDictationLanguage, onDismiss = { settings.onEvent(SettingsEvent.CloseDictationLanguage) })
}

@Composable
private fun projectsModel(app: NavScope): ProjectsViewModel =
    viewModel { ProjectsViewModel(app.vms.settings.workspace, app.vms.settings.computer) }

@Composable
private fun ProjectPage(app: NavScope, id: String) {
    val projects = projectsModel(app)
    val state by projects.state.collectAsStateWithLifecycle()
    val project = state.projects?.firstOrNull { it.id == id }
    if (state.projects == null) {
        ProjectNotThereYetScreen(state, onBack = app.nav::pop)
    } else if (project != null) {
        val accounts = viewModel { ProjectAccountsViewModel(app.vms.settings.workspace) }
        val logins by accounts.state.collectAsStateWithLifecycle()
        OnShown(id) { again -> accounts.show(id, again) }
        Box {
            ProjectScreen(
                state,
                project,
                onBack = app.nav::pop,
                onAskForAccess = { askForAccess(app) },
                accounts = { ProjectAccountRows(logins, state.computer?.canChange == true, accounts::onEvent) },
                onEvent = projects::onEvent,
            )
            ProjectAccountSheet(logins, accounts::onEvent)
        }
    } else {
        // Archived or removed on the computer, or another computer is in use now.
        LaunchedEffect(Unit) { app.nav.pop() }
    }
}

internal fun askForAccess(app: NavScope) = app.vms.settings.onEvent(SettingsEvent.AskForAccess)
