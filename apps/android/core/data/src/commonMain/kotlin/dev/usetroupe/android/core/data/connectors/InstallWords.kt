package dev.usetroupe.android.core.data.connectors

import dev.usetroupe.android.core.data.domain.InstallCard
import dev.usetroupe.android.core.data.domain.InstallEnded
import dev.usetroupe.android.core.model.InstallReview
import dev.usetroupe.android.core.model.InstallReviewValue

/** One line of what the reader approves. [code] is text a computer reads, so it is shown to the letter. */
data class InstallFact(val label: String, val value: String, val code: Boolean = false)

/** What a warning of the computer says ([InstallReview.warnings]). [danger] can hand over the whole computer. */
data class InstallWarning(val text: String, val danger: Boolean = false)

/** What ended an install request, in words. */
data class InstallOutcome(val requestId: String, val title: String, val lines: List<String>)

/** Where a review points: the address, or the command with its arguments on one line. */
fun InstallReview.target(): String = url ?: line().joinToString(" ")

/** The command with its arguments. The computer puts the command first in [InstallReview.argv]. */
private fun InstallReview.line(): List<String> = argv.ifEmpty { listOfNotNull(command) }

/**
 * Everything the review holds: what runs or where it connects, who can use it, what it [does] or what its
 * publisher says of it ([publisherSays], which nobody checked), and what it is given.
 */
fun InstallReview.facts(computer: String, does: String? = null, publisherSays: String? = null): List<InstallFact> = buildList {
    url?.let { add(InstallFact("Connects to", it, code = true)) }
    if (command != null) add(InstallFact("Runs on $computer", line().joinToString("\n") { part -> part.ifEmpty { EMPTY } }, code = true))
    add(InstallFact("Who can use it", "Every agent on $computer, from the next chat on"))
    does?.takeIf { it.isNotBlank() }?.let { add(InstallFact("What it can do", it)) }
    publisherSays?.takeIf { it.isNotBlank() }?.let { add(InstallFact("Its publisher says", it)) }
    if (hostMounts.isNotEmpty()) {
        add(InstallFact("Folders it can change", hostMounts.joinToString("\n") { it.hostPath.replace("\n", "\\n") }, code = true))
    }
    if (env.isNotEmpty()) add(InstallFact("Settings it gets", env.joinToString("\n", transform = ::line), code = true))
    if (headers.isNotEmpty()) add(InstallFact("Sent with every request", headers.joinToString("\n", transform = ::line), code = true))
    provenance?.let { from ->
        val account = from.namespace.account
        val domain = from.namespace.domain
        val by = if (account != null) "GitHub account $account" else domain?.let { "the owner of $it" }
        add(InstallFact("Published by", listOfNotNull(by, "version ${from.version}").joinToString(", ")))
        from.repositoryUrl?.let { add(InstallFact("Source code", it, code = true)) }
    }
}

private const val EMPTY = "(empty)"

/** The computer leaves out a secret, but not the text around it: `Bearer {token}`. */
private fun line(entry: InstallReviewValue): String {
    val value = entry.value
    return when {
        value == null && entry.isSecret -> "${entry.name}: secret, not shown"
        else -> "${entry.name}: ${value.orEmpty().ifEmpty { EMPTY }}"
    }
}

/** The warnings in words, the dangerous ones first. A code this app does not know still warns. */
fun InstallReview.warningWords(computer: String): List<InstallWarning> =
    (listOfNotNull(url?.let(::misleading)?.let { InstallWarning(it, danger = true) }) + warnings.map { warning(it, computer) }).sortedByDescending { it.danger }

private fun warning(code: String, computer: String): InstallWarning =
    when (code) {
        "runs-local-code" -> InstallWarning("This runs a program on $computer with your permissions.")
        "runs-inline-code" -> InstallWarning("It gives a shell code that is written in its arguments. Read every argument first.")
        "mounts-host-path" -> InstallWarning("It can read and change the folders of $computer listed here.")
        "mounts-sensitive-path" ->
            InstallWarning("It gets the root folder, a home folder or Docker's own socket. That gives it control of $computer.", danger = true)
        "not-encrypted" -> InstallWarning("This address has no https. Others on the way can read what is sent, the key too.")
        "sends-data-remote" -> InstallWarning("This sends data from your chats to another server.")
        "mutable-tag" -> InstallWarning("Its image can change later without notice.")
        "deprecated" -> InstallWarning("The registry says to stop using it.")
        "from-file" -> InstallWarning("These values came from a file. You did not type them.")
        else -> InstallWarning("The computer warns about this one: $code")
    }

/** What to say after an answer that did not go through; null when it did, or when the card shows it. */
fun InstallAnswerResult.problem(computer: String): String? = when (this) {
    InstallAnswerResult.Sent, InstallAnswerResult.AlreadyAnswered, is InstallAnswerResult.Missing -> null
    InstallAnswerResult.TooEarly -> "That was too soon after the card changed. Read it, then try again."
    InstallAnswerResult.NotReviewed -> "Review it first. Then you can install it."
    is InstallAnswerResult.NotAllowed -> "This phone may not add connectors on $computer. Answer it there."
    is InstallAnswerResult.Failed -> listOfNotNull("$computer did not take the answer. Try again.", message?.takeIf { it.isNotBlank() }).joinToString(" ")
}

const val ANSWERED_ELSEWHERE = "Already answered"
const val ANSWERED_ELSEWHERE_WHY = "Another device answered it, or the agent stopped waiting for it."

/** The request left while the answer was on its way ([InstallAnswerResult.AlreadyAnswered]). */
fun InstallCard.answeredElsewhere(): InstallOutcome =
    InstallOutcome(requestId, ANSWERED_ELSEWHERE, listOf(ANSWERED_ELSEWHERE_WHY))

/** What happened, and what is left to do. */
fun InstallEnded.words(): InstallOutcome {
    val what = name ?: "The connector"
    val steps = nextSteps.mapNotNull { step ->
        if (step.kind == "oauth") "Sign in to it: open Settings, then Connectors." else step.message.ifBlank { null }
    }
    return when (outcome) {
        "installed" -> InstallOutcome(requestId, "$what is added", steps)
        "already_exists" -> InstallOutcome(requestId, "$what is already there", steps)
        InstallEnded.UNSEEN -> InstallOutcome(requestId, "$what: the request ended", listOf("That happened while this phone was away. Settings, then Connectors shows what is there."))
        else -> InstallOutcome(requestId, "$what was not added", listOf("Nothing was saved.") + steps)
    }
}
