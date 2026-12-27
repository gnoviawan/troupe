package dev.usetroupe.android.nav

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.usetroupe.android.feature.chat.composer.DictationLanguageSetting
import dev.usetroupe.android.feature.settings.SettingsEvent
import dev.usetroupe.android.feature.settings.SettingsScreen
import dev.usetroupe.android.ui.NotificationsRoute
import dev.usetroupe.android.ui.SettingsNav
import dev.usetroupe.android.ui.SettingsViewModel
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/**
 * Settings and its pages. A page is three lines in this file: its route in [SettingsRoute], its
 * saved form in [settingsScreens] and its screen in [SettingsPage]. `app.nav.push(route)` opens it.
 */
sealed interface SettingsRoute : Route {
    data object Settings : SettingsRoute

    /** Settings › Notifications (mockup `s-notif`). */
    data object Notifications : SettingsRoute
}

internal val settingsScreens = listOf(
    screen("settings", SettingsRoute.Settings),
    screen("notifications", SettingsRoute.Notifications),
)

@Composable
internal fun SettingsPage(app: NavScope, route: SettingsRoute) {
    when (route) {
        SettingsRoute.Settings -> SettingsHome(app.vms.settings)
        SettingsRoute.Notifications -> NotificationsRoute(app.vms.notifications, onBack = app.nav::pop)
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
                SettingsNav.Notifications -> app.nav.push(SettingsRoute.Notifications)
                is SettingsNav.OpenUrl -> app.openUrl(nav.url)
            }
        }
    }
    launch { app.vms.settings.clipboard.collect { app.copy(it) } }
}

@Composable
private fun SettingsHome(settings: SettingsViewModel) {
    val state by settings.state.collectAsStateWithLifecycle()
    SettingsScreen(state, settings::onEvent)
    DictationLanguageSetting(state.choosingDictationLanguage, onDismiss = { settings.onEvent(SettingsEvent.CloseDictationLanguage) })
}
