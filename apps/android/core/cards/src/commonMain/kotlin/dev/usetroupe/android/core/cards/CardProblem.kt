package dev.usetroupe.android.core.cards

/** What was wrong with a program, for a log or for the agent that wrote it. */
data class CardProblem(
    /** `unknown-component`, `type-mismatch`, `no-root` and so on (spec 8.3). */
    val code: String,
    val message: String,
    val source: Source = Source.Parser,
    val statement: String? = null,
    val component: String? = null,
    /** Where in the component: `/rows/2`. */
    val path: String? = null,
    val hint: String? = null,
    /** The card still draws all of it. */
    val warning: Boolean = false,
) {
    enum class Source { Parser, Runtime }
}
