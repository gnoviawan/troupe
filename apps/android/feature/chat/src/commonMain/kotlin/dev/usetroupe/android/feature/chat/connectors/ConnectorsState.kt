package dev.usetroupe.android.feature.chat.connectors

import androidx.compose.runtime.Immutable
import dev.usetroupe.android.feature.chat.composer.ViewOnlyCard

/** The connectors of the computer, as the composer shows them. */
@Immutable
data class ConnectorsUiState(
    val list: ConnectorListUi = ConnectorListUi.Loading,
    /** What the open chat runs with; null before a chat starts, and while the computer cannot say. */
    val chat: ChatConnectorsUi? = null,
    /** Set on a phone that can only watch: no switch moves. */
    val viewOnly: ViewOnlyCard? = null,
) {
    val rows: List<ConnectorRowUi> get() = (list as? ConnectorListUi.Ready)?.rows.orEmpty()

    /** The ones the next chat gets. */
    val inUse: List<ConnectorRowUi> get() = rows.filter { it.on && it.unsupportedBy == null }
}

@Immutable
sealed interface ConnectorListUi {
    data object Loading : ConnectorListUi

    /** The computer keeps a list this app cannot read. */
    data object Unreadable : ConnectorListUi

    @Immutable
    data class Ready(val rows: List<ConnectorRowUi>) : ConnectorListUi
}

@Immutable
data class ConnectorRowUi(
    val id: String,
    val name: String,
    val on: Boolean,
    /** A `data:` address; null draws the plug. */
    val logo: String? = null,
    /** Null when it is off, and when the computer does not tell this phone. */
    val status: ConnectorStatusUi? = null,
    /** The agent that cannot use it, by name. */
    val unsupportedBy: String? = null,
)

@Immutable
sealed interface ConnectorStatusUi {
    data object Checking : ConnectorStatusUi

    data class Works(val tools: Int) : ConnectorStatusUi

    /** [opening] from the tap until the browser takes over, [finishing] once it is done; [canSignIn] is false when only the computer can. */
    data class NeedsSignIn(val opening: Boolean = false, val canSignIn: Boolean = true, val finishing: Boolean = false) : ConnectorStatusUi

    data object Unreachable : ConnectorStatusUi

    val words: String
        get() = when (this) {
            Checking -> "Checking"
            is Works -> if (tools == 1) "1 tool" else "$tools tools"
            is NeedsSignIn -> "Needs sign-in"
            Unreachable -> "Unreachable"
        }

    val broken: Boolean get() = this is NeedsSignIn || this == Unreachable
}

@Immutable
sealed interface ChatConnectorsUi {
    /** It has the connectors that are on. */
    data object Current : ChatConnectorsUi

    /** It has the ones of before. */
    data class Previous(val restart: RestartUi = RestartUi.Ready()) : ChatConnectorsUi
}

@Immutable
sealed interface RestartUi {
    /** [asks]: a restart was refused because of work that had just started, so the question is open. */
    data class Ready(val stopsBackgroundWork: Boolean = false, val asks: Boolean = false) : RestartUi

    data class Blocked(val reason: String) : RestartUi

    data object Restarting : RestartUi
}

sealed interface ConnectorEvent {
    data class Switch(val id: String, val on: Boolean) : ConnectorEvent
    data class SignIn(val id: String) : ConnectorEvent
    data class TryAgain(val id: String) : ConnectorEvent

    /** Give the open chat the connectors of now. With [mayStopWork] the user said yes to ending what it does in the background. */
    data class RestartChat(val mayStopWork: Boolean = false) : ConnectorEvent

    /** No to ending that work. */
    data object KeepChat : ConnectorEvent

    /** The connectors' own page in Settings. */
    data object Manage : ConnectorEvent

    /** The page that adds one. */
    data object Add : ConnectorEvent

    /** "Ask for access" on a phone that can only watch. */
    data object AskForAccess : ConnectorEvent
}
