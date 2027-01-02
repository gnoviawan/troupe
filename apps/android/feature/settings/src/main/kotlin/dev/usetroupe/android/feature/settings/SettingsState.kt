package dev.usetroupe.android.feature.settings

import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.vector.ImageVector
import dev.usetroupe.android.core.design.TroupeIcons

/** How this phone looks: follow the phone, or always light or dark. */
enum class ThemeChoice(val label: String) {
    System("System"),
    Light("Light"),
    Dark("Dark"),
}

/** A computer's state as one word beside a dot (`shared/remote-access/status.ts` vocabulary). */
enum class ComputerStatus(val word: String) {
    Online("Online"),
    Connecting("Connecting"),
    NeedsYou("Needs you"),
    Offline("Offline"),
}

/**
 * @param watch set when this phone may look at the computer but not change it
 * @param mayApprove false when the computer says that this phone may not answer what agents ask
 */
@Immutable
data class SettingsComputer(
    val id: String,
    val name: String,
    val status: ComputerStatus,
    val inUse: Boolean = false,
    val watch: WatchOnly? = null,
    val mayApprove: Boolean = true,
) {
    /** A change can reach the computer and it takes changes from this phone. */
    val canChange: Boolean get() = status == ComputerStatus.Online && watch == null
}

/**
 * Why this phone cannot change a computer, in one line.
 *
 * @param code the six digits to compare on the computer, while a request to make changes waits
 * @param ask the button that asks for access; null when there is nothing to ask
 */
@Immutable
data class WatchOnly(val line: String = SettingsCopy.WATCH_ONLY, val code: String? = null, val ask: String? = null) {
    override fun toString(): String = "WatchOnly(line=$line, code=${code?.let { "<redacted>" }}, ask=$ask)"
}

/**
 * The rows of Settings that open a page of their own, in the order of the page. A row shows once its
 * page is in the app and, for a row of the computer, when that computer can do it.
 */
enum class SettingsLink(
    val title: String,
    val icon: ImageVector,
    val onThisPhone: Boolean = false,
    /** Its value is about the open project too, so another project has another value. */
    val ofProject: Boolean = false,
) {
    Connectors("Connectors", TroupeIcons.Plug),
    Agents("Agents", TroupeIcons.Bot),
    Accounts("Accounts and usage", TroupeIcons.KeyRound),
    Skills("Skills", TroupeIcons.Sparkles, ofProject = true),
    Subagents("Subagents", TroupeIcons.Layers),
    Projects("Projects", TroupeIcons.Folder),
    Devices("Devices", TroupeIcons.Smartphone),
    Notifications("Notifications", TroupeIcons.Bell, onThisPhone = true),
}

/**
 * What stands at the end of a [SettingsLink]'s row.
 *
 * @param value null while it is not known, an empty place and never a guess, or when there is nothing to say
 * @param needsYou the value asks for something, in amber
 * @param known whether the computer has said it; without a [value] that is [Nothing]
 */
@Immutable
data class SettingsRow(val value: String? = null, val needsYou: Boolean = false, val known: Boolean = value != null) {
    companion object {
        val Nothing = SettingsRow(known = true)
    }
}

/**
 * Report a bug (`components/bug-report/ReportBugDialog.tsx`): the title and description, then the
 * computer files it with `gh`, or the phone copies the report and opens a prefilled issue.
 */
@Immutable
data class BugReportUi(
    val title: String = "",
    val description: String = "",
    val stage: BugReportStage = BugReportStage.Editing,
    val error: String? = null,
)

@Immutable
sealed interface BugReportStage {
    data object Editing : BugReportStage

    data object Sending : BugReportStage

    /** The computer filed it. */
    data class Filed(val issueUrl: String) : BugReportStage

    /** The computer could not file it: the report is on the clipboard and the issue page opened. */
    data class CopiedInstead(val reason: String?) : BugReportStage
}

@Immutable
data class SettingsUiState(
    /** Signed in to Troupe Connect; otherwise this phone only pairs. */
    val signedIn: Boolean = false,
    /** The GitHub login Connect reported, when signed in. */
    val connectLogin: String? = null,
    /** This phone has saved a computer, also one that is archived. */
    val hasComputers: Boolean = false,
    /** The computer the page is about; null with none in use. */
    val computer: SettingsComputer? = null,
    /** Whether replies draw cards, a setting of [computer]; null while that is not known. */
    val cards: Boolean? = null,
    val cardsNotSaved: Boolean = false,
    val theme: ThemeChoice = ThemeChoice.Dark,
    /** The dictation language by name; null hides the row, on a phone with no recognizer. */
    val dictationLanguage: String? = null,
    val choosingDictationLanguage: Boolean = false,
    /** "Allow plain LAN connections", stored in core:data's `ConnectionSettings`. */
    val allowCleartextDirect: Boolean = false,
    val version: String = "",
    val build: String = "",
    val logCopied: Boolean = false,
    val signingOut: Boolean = false,
    val bugReport: BugReportUi? = null,
) {
    val initials: String
        get() = connectLogin.orEmpty().filter { it.isLetterOrDigit() }.take(2).uppercase().ifEmpty { "?" }

    /** Signing out also forgets the computers, so a phone that only paired has something to leave too. */
    val canSignOut: Boolean get() = signedIn || hasComputers
}

sealed interface SettingsEvent {
    data object Back : SettingsEvent

    data class Open(val link: SettingsLink) : SettingsEvent

    data object OpenAccount : SettingsEvent

    data object OpenComputers : SettingsEvent

    data object OpenAbout : SettingsEvent

    /** "Ask for access": this phone wants to make changes on the computer. */
    data object AskForAccess : SettingsEvent

    data class SetTheme(val theme: ThemeChoice) : SettingsEvent

    /** The sheet itself is the composer's, drawn by the caller. */
    data object OpenDictationLanguage : SettingsEvent

    data object CloseDictationLanguage : SettingsEvent

    data class SetCards(val on: Boolean) : SettingsEvent

    data class AllowCleartextDirect(val allowed: Boolean) : SettingsEvent

    data object CopyConnectionLog : SettingsEvent

    /** Confirmed in the dialog. */
    data object SignOut : SettingsEvent

    data object OpenBugReport : SettingsEvent

    data class BugTitleChange(val value: String) : SettingsEvent

    data class BugDescriptionChange(val value: String) : SettingsEvent

    data object SubmitBugReport : SettingsEvent

    data object OpenFiledIssue : SettingsEvent

    data object CloseBugReport : SettingsEvent
}

/** Words of Settings and its own pages. */
object SettingsCopy {
    /** The way in: Home's avatar and the sign-in screen's link. */
    const val ENTRY = "Settings"
    const val TITLE = "Settings"
    const val BACK = "Back"

    const val ACCOUNT = "Account"
    const val SIGNED_IN = "Signed in with GitHub"
    const val NOT_SIGNED_IN = "Not signed in"
    const val NOT_SIGNED_IN_DETAIL = "This phone reaches your computers by pairing."
    const val SIGN_OUT = "Sign out"
    const val SIGN_OUT_NOTE = "This phone forgets your computers. Your chats stay on them."
    const val SIGN_OUT_CONFIRM_TITLE = "Sign out of Troupe?"
    const val SIGN_OUT_CONFIRM_MESSAGE =
        "This phone forgets your computers, its keys for them and the chats it saved. Your chats stay on your computers. Sign in or pair again to reconnect."

    const val COMPUTERS = "Computers"
    const val MANAGE_COMPUTERS = "Manage computers"
    const val NO_COMPUTERS = "None yet"
    const val ALLOW_CLEARTEXT = "Allow plain LAN connections"
    const val ALLOW_CLEARTEXT_DETAIL = "Unencrypted http:// on your own network"

    const val WATCH_ONLY = "This phone can only watch."
    const val WATCH_ONLY_HOW = "This phone can only watch. You can change that in Settings on {name}."
    const val WATCH_ASK = "Ask for access"
    const val WATCH_ASK_AGAIN = "Ask again"
    const val WATCH_ASKING = "Asking {name}…"
    const val WATCH_WAITING = "Approve this phone on {name}. Check that it shows the same code."

    const val CARDS = "Cards in replies"
    const val CARDS_DETAIL = "Charts and forms instead of plain text"
    const val CARDS_NOT_SAVED = "Not saved on the computer. Try again."

    const val THIS_PHONE = "This phone"
    const val APPEARANCE = "Appearance"
    const val APPEARANCE_SYSTEM_DETAIL = "Same as the phone"
    const val DICTATION = "Dictation"

    const val HELP = "Help"
    const val REPORT_BUG = "Report a bug"
    const val ABOUT = "About"
    const val VERSION = "Version"
    const val BUILD = "Build"
    const val COPY_CONNECTION_LOG = "Copy connection log"
    const val COPY_CONNECTION_LOG_DETAIL = "Paste it into a bug report"
    const val COPIED = "Copied"

    const val SAVE = "Save"
    const val DONE = "Done"

    const val BUG_TITLE = "Report a bug"
    const val BUG_TITLE_FIELD = "Title"
    const val BUG_TITLE_HINT = "What went wrong, in a few words"
    const val BUG_DESCRIPTION_FIELD = "What happened"
    const val BUG_DESCRIPTION_HINT = "What you did, what you expected, what you saw"
    const val BUG_NOTE = "The report includes this phone's connection log and, when the computer allows it, its recent log. Secrets are left out."
    const val BUG_SEND = "Send report"
    const val BUG_SENDING = "Sending…"
    const val BUG_TITLE_EMPTY = "Give the report a short title."
    const val BUG_FILED = "Bug report filed"
    const val BUG_FILED_DETAIL = "The GitHub issue was created."
    const val BUG_OPEN_ISSUE = "Open issue"
    const val BUG_COPIED = "Report copied"
    const val BUG_COPIED_DETAIL = "The computer could not file it, so the report is on the clipboard and the GitHub issue page is open. Paste it there."

    fun named(template: String, name: String): String = template.replace("{name}", name)
}
