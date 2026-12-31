package dev.usetroupe.android.ui

import dev.usetroupe.android.feature.projects.shell.ScopeLink

/**
 * Terminal and GitHub without their computer: what was read last stays, nothing can be done with it, and
 * one sentence says why. The header has the state itself, so a drop that may be over in a moment
 * ([ScopeLink.Reconnecting]) changes nothing here.
 */
internal object AwayWords {
    fun isAway(link: ScopeLink): Boolean = when (link) {
        ScopeLink.Offline, ScopeLink.NeedsYou, ScopeLink.NotAllowed -> true
        ScopeLink.Online, ScopeLink.Connecting, ScopeLink.Reconnecting -> false
    }

    /** Over what the phone read before; null while the computer is there. */
    fun over(link: ScopeLink, computer: String): String? = when {
        !isAway(link) -> null
        link == ScopeLink.Offline -> "This is what the phone read before $computer went offline."
        else -> "This is what the phone read when it was last connected to $computer."
    }

    /** With nothing to show. [what] starts the sentence: "Terminals", or [one] thing: "Issue #12". */
    fun instead(what: String, computer: String, one: Boolean = false): String =
        "$what ${if (one) "shows" else "show"} here once $computer is connected."

    /** For a tap that needs the computer now. */
    fun refused(computer: String): String = "$computer is not connected."
}
