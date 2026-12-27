package dev.usetroupe.android.feature.hosts

/**
 * Every user-visible string of the get-connected flow (mockup flow A,
 * `ux-mobile-android/mockup/parts/a-onboarding.html`).
 *
 * Text between `**` pairs is drawn in the foreground ink at medium weight ([emphasized]).
 */
object ConnectCopy {
    // --- Shared ---------------------------------------------------------------
    const val BACK = "Back"
    const val CANCEL = "Cancel"
    const val CANCELLING = "Cancelling…"
    const val CLOSE = "Close"
    const val CONNECT = "Connect"
    const val COPY = "Copy"
    const val COPIED = "Copied"
    const val TRY_AGAIN = "Try again"
    const val USE_ANOTHER_COMPUTER = "Use another computer"
    const val SWITCH_COMPUTER = "Switch computer"
    const val SCAN_QR = "Scan QR code"

    /** `@gn`, or "your GitHub account" before the account is known. */
    fun handle(login: String?): String = if (login.isNullOrBlank()) "your GitHub account" else "@$login"

    /** Up to two letters of the login for the avatar (`gn` -> `GN`); empty when unknown. */
    fun initials(login: String?): String = login.orEmpty().filter { it.isLetterOrDigit() }.take(2).uppercase()

    fun watching(login: String?): String = "Watching ${handle(login)} for a new computer…"

    // --- Welcome (a-welcome) --------------------------------------------------
    const val OWN_SERVER = "I run my own server"
    const val WELCOME_HERO = "Your coding agents,\nin your pocket."
    const val WELCOME_BODY =
        "Check on them, answer when they ask, and start new tasks while they run on your computer."
    const val HOW_IT_WORKS = "How it works"
    val HOW_IT_WORKS_STEPS = listOf(
        "Troupe runs on your computer.",
        "Sign in here with the same GitHub.",
        "Your computers show up by themselves.",
    )
    const val CONTINUE_WITH_GITHUB = "Continue with GitHub"
    const val PAIR_INSTEAD = "Pair with a code instead"
    const val PRIVACY =
        "GitHub is only used to find your computers. Nothing else is shared. Chats are end-to-end encrypted."
    const val WAITING_FOR_GITHUB = "Waiting for GitHub…"
    const val REOPEN = "Reopen"

    // --- Your computers, empty (a-no-computers) -------------------------------
    const val YOUR_COMPUTERS = "Your computers"
    const val YOUR_COMPUTERS_BODY = "Every computer you sign in to Troupe on shows up here."
    const val NO_COMPUTERS_TITLE = "No computers yet"
    const val ACCOUNT_AND_SETTINGS = "Account and settings"
    const val ARCHIVED = "Archived"
    const val RESTORE = "Restore"
    const val ADD_A_COMPUTER = "Add a computer"
    const val SIGN_OUT = "Sign out"

    fun noComputersBody(login: String?): String =
        "Install Troupe on a computer and sign in there as **${handle(login)}**. It shows up here by itself."

    fun restore(name: String): String = "Restore $name"

    fun signedInAs(login: String?): String = "Signed in as **${handle(login)}**"

    // --- Add a computer (a-add-computer) --------------------------------------
    const val ADD_TITLE = "Add a computer"
    const val TAB_SCREEN = "It has a screen"
    const val TAB_SERVER = "It's a server"
    const val TAB_LINK = "I have a link"
    const val STEP_INSTALL = "Install Troupe on it."
    const val DOWNLOAD_URL = "usetroupe.dev/download"
    const val SHARE_DOWNLOAD = "Share download link"
    const val STEP_APPEARS = "That's all. It appears in Your computers."
    const val STEP_SERVER_RUN = "On the server, run"
    const val COPY_COMMAND = "Copy command"
    const val STEP_SERVER_APPROVE =
        "Approve it from Troupe on a computer you're signed in to: Remote access › Add a computer › It's a server."
    const val LINK_NOTE = "The computer's owner approves this phone before it can do anything."
    const val SCAN_CARD_TITLE = "Troupe already open on it?"
    const val SCAN_CARD_BODY = "Scan the code in Remote access › Connect a device."

    fun stepSignIn(login: String?): String = "Sign in with GitHub as **${handle(login)}** when it asks."

    fun serverCommand(login: String?): String =
        "troupe-server connect request --for ${if (login.isNullOrBlank()) "<your-github-login>" else login}"

    // --- Pair with a code (a-pair-code) ---------------------------------------
    const val PAIR_TITLE = "Pair with a code"
    const val PAIR_STEP_OPEN =
        "On your computer, open Troupe › Remote access › Connect a device and copy the pairing link."
    const val ENTRY_LABEL = "Pairing link or code"

    /** The E2E connect flow taps this exact text. */
    const val ENTRY_PLACEHOLDER = "Paste a link or code"
    const val PASTE = "Paste"
    const val ADDRESS_LABEL = "Computer's address"
    const val ADDRESS_PLACEHOLDER = "https://studio.local:8188"
    const val SCAN_INSTEAD = "Scan a QR code instead"

    // --- Scan (a-scan) --------------------------------------------------------
    const val SCAN_HINT = "Point at the QR code on your computer"
    const val TORCH_ON = "Turn on flashlight"
    const val TORCH_OFF = "Turn off flashlight"
    const val WHERE_TITLE = "Where's the code?"
    const val WHERE_BODY = "On your computer, open Troupe, then Remote access › Connect a device."
    const val ENTER_CODE_INSTEAD = "Enter a code instead"
    const val CAMERA_RATIONALE = "Troupe uses the camera only to read this code"
    const val ALLOW_CAMERA = "Allow camera"
    const val CAMERA_OFF = "Camera is off for Troupe"
    const val CAMERA_UNAVAILABLE = "This phone has no camera Troupe can use."
    const val OPEN_SETTINGS = "Open settings"
    const val CONNECTING = "Connecting…"

    // --- Waiting for approval (a-device-wait) ---------------------------------
    const val PHONE_CODE = "This phone's code"
    const val APPROVE_ANOTHER_WAY = "Approve another way"
    const val OTHER_WAY_DEVICE = "Or approve from another signed-in device: Remote access › Devices."
    const val ASK_AGAIN = "Ask again"
    const val REJECTED_BODY = "Ask again to send a new request, or open another computer."

    fun allowTitle(host: String): String = "Allow this phone on $host"

    fun allowBody(host: String): String = "$host asks before a new device can open it."

    fun onHost(host: String): String = "On $host"

    fun stepGoTo(host: String, device: String): String = "Go to $host. A box asks to allow **$device**."

    fun stepCheckCode(code: String): String = "Check it shows **$code**."

    fun stepAllow(host: String): String = "Choose **Allow**. This phone opens $host by itself."

    fun waitingFor(host: String): String = "Waiting for $host…"

    fun otherWayRun(host: String): String = "On $host, run"

    fun approveCommand(code: String): String = "troupe-server devices approve --code $code"

    fun rejectedTitle(host: String): String = "$host didn't allow this phone"

    /** `m:ss`, counting up (`0:24`, `12:05`). */
    fun elapsed(ms: Long): String {
        val total = (ms / 1000).coerceAtLeast(0)
        return "${total / 60}:${(total % 60).toString().padStart(2, '0')}"
    }

    // --- Remote access off (a-policy-off) -------------------------------------
    const val POLICY_BODY =
        "Its administrator turned it off, so phones and browsers can't open it. Nothing is wrong with this phone."
    const val OWNER_CAN = "What the owner can do"
    const val CHECK_AGAIN = "Check again"

    fun policyTitle(host: String): String = "Remote access is off on $host"

    fun policySteps(host: String): List<String> = listOf(
        "On $host, open Troupe › Settings › Remote access.",
        "If it says \"Turned off by your admin\", ask the admin to allow it.",
        "Once it's on, $host opens here by itself.",
    )

    // --- Connected (a-paired) -------------------------------------------------
    const val ONLINE = "Online"
    const val FULL_CONTROL = "Full control"
    const val VIEW_ONLY = "View only"
    const val WHAT_NOW = "What you can do now"
    const val START_TASK = "Start a task"
    const val START_TASK_DETAIL = "Pick an agent and a project"
    const val ANSWER = "Answer when an agent asks"
    const val ANSWER_DETAIL = "Allow a command or reply"
    const val OPEN_CHATS = "Open chats"
    const val ADD_ANOTHER = "Add another computer"

    fun connectingTo(host: String): String = "Connecting to $host…"

    fun isConnected(host: String): String = "$host is connected"

    fun pairedBody(host: String, viewOnly: Boolean): String =
        if (viewOnly) {
            "You can watch chats and browse files. Ask on $host to make changes."
        } else {
            "From this phone you can prompt agents, run commands and edit files on $host."
        }

    // --- Reconnecting (a-reconnecting) ----------------------------------------
    const val RETRY_NOW = "Retry now"

    fun reconnectingTo(host: String): String = "Reconnecting to $host"

    fun seconds(n: Int): String = "$n s"

    fun showingFrom(time: String): String = "Showing chats from $time. They may be out of date."

    // --- Computer offline (a-offline) -----------------------------------------
    const val RETRY = "Retry"
    const val PAIR_AGAIN = "Pair again"
    const val DETAILS = "Details"
    const val SAVED_ON_PHONE = "Saved on this phone"
    const val READ_ONLY = "Read only"
    const val NOT_ANSWERING = "Troupe isn't answering."
    const val KEY_NOT_ACCEPTED = "This phone's key is no longer accepted."

    fun isOffline(host: String): String = "$host is offline"

    fun seenAgo(label: String): String = "seen $label ago"

    fun offlineBody(host: String): String =
        "Troupe isn't running on $host. Wake it or open Troupe there, and it reconnects by itself."

    fun cantReach(host: String): String = "Can't reach $host"

    /** Why a computer may still be reachable: [kinds] are the route kinds skipped ("Tailnet", "LAN"). */
    fun plainRoutesOff(kinds: List<String>): String =
        "It also has plain http addresses (${kinds.joinToString()}) this phone skips. " +
            "Turn on Allow plain LAN connections in Settings, under Computers, to try them."

    fun needsPairing(host: String): String = "$host needs pairing again"

    fun refused(host: String): String = "$host refused this phone"

    fun switchTo(name: String): String = "Switch to $name"
}
