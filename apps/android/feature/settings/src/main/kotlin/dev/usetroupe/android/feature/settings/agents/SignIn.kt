package dev.usetroupe.android.feature.settings.agents

import androidx.compose.runtime.Immutable

/** An agent being signed in on the computer, from this phone. The links and codes in it are secrets. */
@Immutable
data class SignInUi(
    /** The agent, "Codex". */
    val agent: String,
    val computer: String,
    /** The account it is for, when the agent has several. */
    val account: String? = null,
    val step: SignInStep = SignInStep.Starting,
) {
    // An account's name can be an email.
    override fun toString(): String = "SignInUi(agent=$agent, step=$step)"
}

sealed interface SignInStep {
    data object Starting : SignInStep

    /** The agent offers several ways. */
    @Immutable
    data class Choose(val ways: List<SignInWay>) : SignInStep

    /** Waiting for the agent, with nothing for the person to do. */
    data object Waiting : SignInStep

    /** A page that ends with a code to paste here. */
    @Immutable
    data class PasteCode(val url: String, val typed: String = "", val sending: Boolean = false, val error: String? = null) : SignInStep {
        override fun toString(): String = "PasteCode(sending=$sending, error=$error)"
    }

    /** A page that ends on an address only the computer can open, so it is pasted here. */
    @Immutable
    data class PasteAddress(
        val url: String,
        val typed: String = "",
        val sending: Boolean = false,
        val error: String? = null,
        /** The page opened on the computer already, and there is nothing to paste. */
        val openedThere: Boolean = false,
    ) : SignInStep {
        override fun toString(): String = "PasteAddress(sending=$sending, error=$error, openedThere=$openedThere)"
    }

    /** A page and the code to enter there. [code] is null when [text] is all the agent said. */
    @Immutable
    data class EnterCode(val url: String, val text: String, val code: String?, val opened: Boolean = false) : SignInStep {
        override fun toString(): String = "EnterCode(opened=$opened)"
    }

    @Immutable
    data class Done(val line: String) : SignInStep

    @Immutable
    data class Failed(val line: String, val canRetry: Boolean = true) : SignInStep
}

/** One way to sign in, in the agent's words. */
@Immutable
data class SignInWay(val id: String, val name: String, val detail: String? = null)

sealed interface SignInEvent {
    data class Pick(val wayId: String) : SignInEvent

    /** The person went to the page. */
    data object Opened : SignInEvent

    data class Typed(val text: String) : SignInEvent {
        override fun toString(): String = "Typed"
    }

    data object Send : SignInEvent

    data object Retry : SignInEvent

    data object Close : SignInEvent
}

/** What the sheet does with the phone around it. Both get a secret. */
@Immutable
class SecretActions(val open: (url: String) -> Unit, val copy: (text: String) -> Unit)

object SignInCopy {
    const val TITLE = "Sign in to {name}"
    const val STARTING = "Starting {name} on {computer}…"
    const val WAITING = "Waiting for {name}…"
    const val CHOOSE = "{name} can sign in in more than one way."
    const val FOR_ACCOUNT = "For the account “{name}”."

    const val OPEN = "Open sign-in page"
    const val COPY_LINK = "Copy link"
    const val COPY_CODE = "Copy code"
    const val CANCEL = "Cancel sign-in"
    const val RETRY = "Try again"
    const val DONE = "Done"

    const val PASTE_CODE = "Open the page and sign in. It then shows a code: copy it and paste it here."
    const val PASTE_CODE_FIELD = "Code from the page"
    const val FINISH = "Finish sign-in"
    const val FINISHING = "Finishing…"
    const val OTHER_ACCOUNT = "Already signed in there with another account? Sign out there first, or open the page in a private tab."

    const val PASTE_ADDRESS = "Open the page and sign in. It ends on a page that does not load: copy its address and paste it here."
    const val PASTE_ADDRESS_FIELD = "Address of that page"
    const val ADDRESS_HINT = "http://localhost:…"
    const val OPENED_THERE = "The page opened on {computer}. Finish it there, or open it here."

    const val ENTER_CODE = "Open the page and enter this code."
    const val ENTER_CODE_OPENED = "Finish on the page that opened. This closes by itself."

    const val CODE_EMPTY = "Paste the code first."
    const val CODE_SHORT = "The code is not complete. Copy all of it."
    const val CODE_BUSY = "Still checking the last code. Wait a moment, then try again."
    const val ADDRESS_WRONG = "Paste the address that starts with http://localhost or http://127.0.0.1."
    const val ADDRESS_REFUSED = "{name} did not take this address. Start again and paste the new one."

    const val SIGNED_IN = "{name} is signed in on {computer}."
    const val ASKS_NOTHING = "{name} does not ask for a sign-in."
    const val ONLY_THERE = "{name} signs in only on the computer itself. Open Troupe on {computer}."
    const val NO_ANSWER = "The computer did not answer. Try again."
    const val VIEW_ONLY = "This phone can only watch this computer."
    const val TOO_OLD = "Troupe on {computer} is too old for this. Update it there."
    const val AGENT_MISSING = "{name} is not set up on {computer}."
}
