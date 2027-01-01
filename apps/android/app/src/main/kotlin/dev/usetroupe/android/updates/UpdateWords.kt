package dev.usetroupe.android.updates

import dev.usetroupe.android.updates.Update.Why
import kotlin.math.roundToInt

/** What [Update] says, and its one button. */
internal data class UpdateWords(val title: String, val detail: String, val button: String, val enabled: Boolean = true)

internal object UpdatesCopy {
    const val SECTION = "Updates"
    const val AUTOMATIC = "Update automatically"
    const val AUTOMATIC_DETAIL = "On Wi-Fi, while you are not using Troupe"
    const val PUT_AWAY = "Not now"
    const val ALLOW = "Allow updates"
    const val UPDATE = "Update now"
    private const val CHECK = "Check now"
    private const val AGAIN = "Try again"
    private const val ALLOW_DETAIL = "Lets Troupe install updates. Android asks once."

    fun of(update: Update): UpdateWords = when (update) {
        Update.UpToDate -> UpdateWords("Up to date", "This is the newest version.", CHECK)
        Update.NotLooked -> UpdateWords("Not checked lately", "See if there is a new version.", CHECK)
        Update.Looking -> UpdateWords("Checking…", "Asks GitHub for a new version.", CHECK, enabled = false)
        is Update.Found -> UpdateWords("${update.version.name} is out", if (update.byHand) "${update.version.size} to download." else "${update.version.size}. Comes by itself on Wi-Fi.", "Download")
        is Update.NeedsPermission -> UpdateWords(update.version?.let { "${it.name} is out" } ?: "Not allowed yet", ALLOW_DETAIL, ALLOW)
        is Update.Downloading -> UpdateWords("${update.version.name} is coming", "Downloading ${update.version.size}.", UPDATE, enabled = false)
        is Update.Ready -> UpdateWords(
            "${update.version.name} is ready",
            if (update.byHand) "Updating closes Troupe. Open it again after." else "Installs while you are away. Updating now closes Troupe.",
            UPDATE,
        )
        is Update.Installing -> UpdateWords("${update.version.name} installs", "Troupe closes. Open it again in a moment.", UPDATE, enabled = false)
        is Update.Failed -> UpdateWords(failed(update), why(update), AGAIN)
    }

    /** [of], where no title says that this is about updates. */
    fun onHome(update: Update): UpdateWords = when (update) {
        is Update.NeedsPermission -> of(update).copy(detail = "Let Troupe install its updates. Android asks once.", button = "Allow")
        else -> of(update)
    }

    private fun failed(update: Update.Failed): String {
        val version = update.version ?: return "Could not check"
        return if (update.why == Why.HalfPublished) "${version.name} is not ready" else "${version.name} failed"
    }

    private fun why(failed: Update.Failed): String = when (failed.why) {
        Why.Unreachable -> "GitHub did not answer. Check your connection."
        Why.HalfPublished -> "Still being published. Try again soon."
        Why.Room -> "This phone does not have enough free space."
        // It is gone, so trying again costs as much once more.
        Why.WrongFile -> listOfNotNull("The file was not a Troupe update.", failed.version?.let { "${it.size} to try again." }).joinToString(" ")
        Why.Refused -> "Android did not install it."
    }

    /** All that [of] can say about [version], for the room it takes. */
    fun all(version: NewVersion): List<UpdateWords> = listOf(
        Update.UpToDate,
        Update.NotLooked,
        Update.Looking,
        Update.Found(version, byHand = true),
        Update.Found(version, byHand = false),
        Update.NeedsPermission(version),
        Update.Downloading(version),
        Update.Ready(version, byHand = true),
        Update.Ready(version, byHand = false),
        Update.Installing(version),
    ).plus(Why.entries.map { Update.Failed(version, it) }).map(::of)

    private val NewVersion.name: String get() = "Version $number"

    private val NewVersion.size: String get() = "${(bytes / 1_000_000.0).roundToInt().coerceAtLeast(1)} MB"
}

/** What Home says about an update: only what waits for the person, until they put it away. */
internal val UpdatesState.note: Update?
    get() = update.takeIf { it.version != null && it.version?.code != putAway && automatic && it.waitsForThePerson }

private val Update.waitsForThePerson: Boolean
    get() = when (this) {
        is Update.NeedsPermission -> true
        is Update.Ready -> byHand
        is Update.Failed -> why == Why.Refused || why == Why.WrongFile
        else -> false
    }
