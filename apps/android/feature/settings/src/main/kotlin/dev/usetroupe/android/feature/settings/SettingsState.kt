package dev.usetroupe.android.feature.settings

import androidx.compose.runtime.Immutable

/** How this phone looks: follow the phone, or always dark or light (mockup `b-settings` Appearance). */
enum class ThemeChoice(val label: String) {
    System("System"),
    Dark("Dark"),
    Light("Light"),
}

/** A computer's state as one word beside a dot (`shared/remote-access/status.ts` vocabulary). */
enum class ComputerStatus(val word: String) {
    Online("Online"),
    Connecting("Connecting"),
    NeedsYou("Needs you"),
    Offline("Offline"),
}

@Immutable
data class SettingsComputer(val id: String, val name: String, val status: ComputerStatus, val inUse: Boolean = false)

/** The project this phone shows, which Project settings edits. */
@Immutable
data class SettingsProject(val id: String, val name: String, val path: String?)

/** The project name being edited, with the host's refusal when it said no. */
@Immutable
data class ProjectRename(val value: String, val saving: Boolean = false, val error: String? = null)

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
    val computers: List<SettingsComputer> = emptyList(),
    val project: SettingsProject? = null,
    val projectRename: ProjectRename? = null,
    val theme: ThemeChoice = ThemeChoice.Dark,
    /** The dictation language by name; null hides the row, on a phone with no recognizer. */
    val dictationLanguage: String? = null,
    val choosingDictationLanguage: Boolean = false,
    /** Whether replies draw cards, a setting of the shown computer; null hides the row, with no computer to ask. */
    val cards: Boolean? = null,
    val cardsNotSaved: Boolean = false,
    /** What this phone notifies about, in a few words. */
    val notifications: String = SettingsCopy.NOTIFICATIONS_NONE,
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
}

sealed interface SettingsEvent {
    data object Back : SettingsEvent

    /** Settings › Computers, from the group heading's rows. */
    data object OpenComputers : SettingsEvent

    data class SetTheme(val theme: ThemeChoice) : SettingsEvent

    /** The sheet itself is the composer's, drawn by the caller. */
    data object OpenDictationLanguage : SettingsEvent

    data object CloseDictationLanguage : SettingsEvent

    data class SetCards(val on: Boolean) : SettingsEvent

    data object OpenNotifications : SettingsEvent

    data class AllowCleartextDirect(val allowed: Boolean) : SettingsEvent

    data object CopyConnectionLog : SettingsEvent

    /** Confirmed in the dialog. */
    data object SignOut : SettingsEvent

    data object StartProjectRename : SettingsEvent

    data class ProjectNameChange(val value: String) : SettingsEvent

    data object SaveProjectRename : SettingsEvent

    data object CancelProjectRename : SettingsEvent

    data object OpenBugReport : SettingsEvent

    data class BugTitleChange(val value: String) : SettingsEvent

    data class BugDescriptionChange(val value: String) : SettingsEvent

    data object SubmitBugReport : SettingsEvent

    data object OpenFiledIssue : SettingsEvent

    data object CloseBugReport : SettingsEvent
}

/** Copy. Groups and rows follow the mockup (`b-settings`); the rest is written in its voice. */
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
    const val SIGN_OUT_CONFIRM_TITLE = "Sign out of Troupe?"
    const val SIGN_OUT_CONFIRM_MESSAGE =
        "This phone forgets your computers, its keys for them and the chats it saved. Your chats stay on your computers. Sign in or pair again to reconnect."
    const val CANCEL = "Cancel"

    const val COMPUTERS = "Computers"
    const val NO_COMPUTERS = "No computers yet"
    const val MANAGE_COMPUTERS = "Manage computers"

    const val PROJECT = "Project"
    const val PROJECT_NAME = "Name"
    const val PROJECT_FOLDER = "Folder"
    const val RENAME = "Rename"
    const val RENAME_PROJECT = "Rename project"
    const val SAVE = "Save"
    const val PROJECT_NAME_EMPTY = "Give the project a name."

    const val APPEARANCE = "Appearance"

    const val DICTATION = "Dictation"
    const val DICTATION_LANGUAGE = "Language"

    const val CHATS = "Chats"
    const val CARDS = "Cards in replies"
    const val CARDS_DETAIL =
        "Draw an agent's openui code blocks as cards, tables and controls. New chats are told how to write them. While this is off, they show as code."
    const val CARDS_NOTE = "This applies to every device that uses this computer."
    const val CARDS_NOT_SAVED = "The computer did not save this. Try again."

    const val NOTIFICATIONS = "Notifications"
    const val ON_THIS_PHONE = "On this phone"
    const val NOTIFICATIONS_NONE = "Off"

    const val ADVANCED = "Advanced"
    const val ALLOW_CLEARTEXT = "Allow plain LAN connections"
    const val ALLOW_CLEARTEXT_DETAIL = "Unencrypted http:// on your own network"

    const val ABOUT = "About"
    const val VERSION_ROW = "Version {version}"
    const val BUILD_ROW = "Build {build}"
    const val REPORT_BUG = "Report a bug"

    const val LOGS = "Logs and bug reports"
    const val COPY_CONNECTION_LOG = "Copy connection log"
    const val COPY_CONNECTION_LOG_DETAIL = "Paste it into a bug report"
    const val COPIED = "Copied"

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
    const val DONE = "Done"

    fun fill(template: String, key: String, value: String): String = template.replace("{$key}", value)
}
