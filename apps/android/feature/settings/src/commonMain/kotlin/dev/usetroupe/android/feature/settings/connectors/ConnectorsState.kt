package dev.usetroupe.android.feature.settings.connectors

import androidx.compose.runtime.Immutable
import dev.usetroupe.android.core.data.connectors.ConnectorStatus
import dev.usetroupe.android.core.data.connectors.InstallFact
import dev.usetroupe.android.core.data.connectors.InstallValues
import dev.usetroupe.android.core.data.connectors.InstallWarning
import dev.usetroupe.android.core.design.AgentLogoSpec
import dev.usetroupe.android.core.model.InstallField
import dev.usetroupe.android.feature.settings.SettingsComputer

/** The list of connectors and the page of each. */
@Immutable
data class ConnectorsUi(
    val computer: SettingsComputer? = null,
    val list: ConnectorListUi = ConnectorListUi.Loading,
    /** The computer is too old to say how a connector does or to have the phone sign in. */
    val saysNothing: Boolean = false,
) {
    val rows: List<SettingsConnector> get() = (list as? ConnectorListUi.Ready)?.rows.orEmpty()

    val canChange: Boolean get() = computer?.canChange == true
}

@Immutable
sealed interface ConnectorListUi {
    data object Loading : ConnectorListUi

    /** The computer keeps a list this app cannot read. */
    data object Unreadable : ConnectorListUi

    @Immutable
    data class Ready(val rows: List<SettingsConnector>) : ConnectorListUi
}

/** Where the sign-in of a connector is. */
enum class SignInStep {
    None,

    /** The computer makes the page. */
    Opening,

    /** The page is in the browser. */
    InBrowser,

    /** The browser is done, and the computer signs in with what it brought back. */
    Finishing,
}

@Immutable
data class SettingsConnector(
    val id: String,
    val name: String,
    /** Where it points, without anything secret. */
    val address: String,
    val on: Boolean,
    /** A `data:` address; null draws the plug. */
    val logo: String? = null,
    /** Null when it is off, and when the computer does not tell this phone. */
    val status: ConnectorStatus? = null,
    val signIn: SignInStep = SignInStep.None,
    val works: WorksWith = WorksWith.Unknown,
    /** What the computer runs, a line for each argument; empty for a server on the web. */
    val command: List<String> = emptyList(),
) {
    val isCommand: Boolean get() = command.isNotEmpty()
}

/** An agent that can use a connector. */
@Immutable
data class ConnectorAgent(val name: String, val logo: AgentLogoSpec)

/** What the agents of the computer said they can do. One that never ran said nothing. */
@Immutable
data class WorksWith(val agents: List<ConnectorAgent>, val not: List<String>, val everyone: Boolean = false) {
    companion object {
        val Unknown = WorksWith(emptyList(), emptyList())
    }
}

sealed interface ConnectorsEvent {
    data class Switch(val id: String, val on: Boolean) : ConnectorsEvent

    data class SignIn(val id: String) : ConnectorsEvent

    data class TryAgain(val id: String) : ConnectorsEvent

    data class Remove(val id: String) : ConnectorsEvent

    /** The address a sign-in ended at, by hand. It holds the code. */
    class PasteAddress(val text: String) : ConnectorsEvent
}

/** The fields of a server on the web, to add or to change. */
@Immutable
data class ConnectorForm(
    /** The connector it changes; null for a new one. */
    val id: String? = null,
    val name: String = "",
    val address: String = "",
    /** What is typed as the key. A saved one is never here. */
    val key: String = "",
    /** The name it gets when the field stays blank. */
    val nameHint: String? = null,
    /** The computer has a key for it, and it stays unless one is typed or [dropKey] is set. */
    val keySaved: Boolean = false,
    val dropKey: Boolean = false,
    val otherHeaders: List<String> = emptyList(),
    val nameProblem: String? = null,
    val addressProblem: String? = null,
    val keyProblem: String? = null,
    /** The key looks like the name of a variable, and the computer looks none up. */
    val keyIsVariable: Boolean = false,
    val saving: Boolean = false,
    val problem: String? = null,
    val review: ReviewUi? = null,
) {
    // An address can hold a key too.
    override fun toString(): String = "ConnectorForm(id=$id, name=$name, saving=$saving)"
}

sealed interface FormEvent {
    data class Name(val text: String) : FormEvent

    class Address(val text: String) : FormEvent

    class Key(val text: String) : FormEvent

    data class DropKey(val drop: Boolean) : FormEvent

    /** "Review", or "Save" on a page that only renames. */
    data object Submit : FormEvent

    data object Approve : FormEvent

    data object CloseReview : FormEvent
}

/** What somebody agrees to before it is saved. */
@Immutable
data class ReviewUi(
    val title: String,
    val facts: List<InstallFact>,
    val warnings: List<InstallWarning>,
    val approve: String = ConnectorsCopy.ADD,
    val saving: Boolean = false,
    val problem: String? = null,
) {
    /** A long review can push a warning at its end out of sight, so there it goes first. */
    val warnFirst: Boolean get() = warnings.size > 1 || warnings.any { it.danger } || facts.sumOf { fact -> fact.value.lines().sumOf { 1 + it.length / LONG_LINE } } > SHORT_REVIEW

    private companion object {
        const val SHORT_REVIEW = 8

        /** Signs in a line that is wrapped more than once. */
        const val LONG_LINE = 100
    }
}

@Immutable
data class CatalogUi(
    val computer: SettingsComputer? = null,
    val query: String = "",
    val list: CatalogListUi = CatalogListUi.Loading,
    val install: InstallUi? = null,
)

@Immutable
sealed interface CatalogListUi {
    data object Loading : CatalogListUi

    data class Failed(val words: String) : CatalogListUi

    /** @param popular the well-known ones; empty while something is searched, and when the computer has none of them */
    @Immutable
    data class Ready(val popular: List<CatalogRow>, val items: List<CatalogRow>, val more: Boolean, val loadingMore: Boolean = false) : CatalogListUi
}

@Immutable
data class CatalogRow(
    /** The full name in the registry. */
    val id: String,
    val title: String,
    val description: String,
    val logo: String? = null,
    val added: Boolean = false,
    /** Why the computer cannot add it. */
    val cannot: String? = null,
)

/** An install from the catalog, in one sheet. */
@Immutable
sealed interface InstallUi {
    val title: String

    data class Asking(override val title: String) : InstallUi

    @Immutable
    data class Fields(
        override val title: String,
        val fields: List<InstallField>,
        val values: InstallValues,
        val missing: Set<String> = emptySet(),
        val problem: String? = null,
        val busy: Boolean = false,
    ) : InstallUi

    data class Review(override val title: String, val review: ReviewUi, val hasFields: Boolean) : InstallUi

    data class Failed(override val title: String, val words: String, val again: Boolean) : InstallUi
}

sealed interface CatalogEvent {
    data class Search(val words: String) : CatalogEvent

    data object More : CatalogEvent

    data object Retry : CatalogEvent

    data class Add(val id: String) : CatalogEvent

    class Type(val field: String, val text: String) : CatalogEvent

    data object Review : CatalogEvent

    data object Back : CatalogEvent

    data object Approve : CatalogEvent

    data object StartOver : CatalogEvent

    data object Close : CatalogEvent
}

object ConnectorsCopy {
    const val TITLE = "Connectors"
    const val LEAD = "Every agent here can use these. A change counts for the next chat you start."
    const val ADD_TITLE = "Add a connector"
    const val ADD = "Add"
    const val NONE = "No connectors yet"
    const val NONE_HOW = "Connect Linear, GitHub or your own server. Every agent on {name} can use it."
    const val UNREADABLE = "This app cannot read the connector list of {name}. Update the app, or change it on {name}."
    const val LOADING = "Loading connectors"
    const val WAITS = "Waiting for {name} to send its connectors."
    const val AWAY = "The connectors show when {name} is back."
    const val SIGN_IN = "Sign in"
    const val OPENING = "Opening…"
    const val FINISHING = "Finishing…"
    const val BROWSER_DONE = "The browser is done."
    const val TRY_AGAIN = "Try again"
    const val USE = "Use in chats"
    const val USE_WHEN = "From the next chat on"
    const val WORKS_WITH = "Works with"
    const val WORKS_LATER = "Known once an agent has started"
    const val ADDRESS = "Address and keys"
    const val TOOLS = "Tools"
    const val REMOVE = "Remove"
    const val TOO_OLD = "Troupe on {name} is too old to check this connector. Update it there. If this one needs a sign-in, do it on {name}."
    const val COMMAND = "Runs on {name}"
    const val COMMAND_HOW = "A command can be changed only on {name}."
    const val WANTS_SIGN_IN = "{name} wants you to sign in."
    const val IN_BROWSER = "Finish the sign-in in the browser."
    const val CHECKING = "Checking"
    const val PASTE_HOW = "Page did not come back? Copy its address and paste it here."
    const val PASTE = "Paste"
    const val WITH_LINK = "Add with a link"
    const val SEARCH = "Search the catalog"
    const val POPULAR = "Popular"
    const val ALL = "All"
    const val ADDED = "Added"
    const val NO_MATCH = "Nothing in the catalog matches \"{words}\". You can add it with a link."
    const val LOADING_CATALOG = "Loading the catalog"
    const val WAITS_CATALOG = "Waiting for {name} to send its catalog."
    const val EMPTY_CATALOG = "The catalog of {name} is empty. You can add one with a link."
    const val FIELD_ADDRESS = "Address"
    const val FIELD_ADDRESS_HOW = "{name} connects to it, not this phone."
    const val FIELD_NAME = "Name"
    const val FIELD_KEY = "Key, if it needs one"
    const val FIELD_KEY_HINT = "Paste a token"
    const val FIELD_KEY_SAVED = "Saved. Type to replace it."
    const val FIELD_KEY_HOW = "Saved as plain text on {name}, and every paired device can read it."
    const val FIELD_KEY_VARIABLE = "{name} sends this exactly as typed. It does not look up a variable here."
    const val DROP_KEY = "Remove the key"
    const val KEEP_KEY = "Keep the key"
    const val KEY_DROPPED = "The key goes when you save."
    const val ALSO_SENDS = "It also sends {names}. Change that on {name}."
    const val COMMAND_NOT_LINK = "Is it a command and not a link? Ask an agent to add it, then approve it here."
    const val REVIEW = "Review"
    const val SAVE = "Save"
    const val CANCEL = "Cancel"
    const val BACK = "Back"
    const val CHANGE_TITLE = "Change {name}?"
    const val INSTALL_TITLE = "Add {name}?"
    const val ASKING = "Asking {name} what it needs…"
    const val FILL_IN = "Fill this in to go on"
    const val SECRET_HOW = "Saved as plain text on {name}, and every paired device can read it."

    fun String.of(name: String?): String = replace("{name}", name ?: "the computer")
}
