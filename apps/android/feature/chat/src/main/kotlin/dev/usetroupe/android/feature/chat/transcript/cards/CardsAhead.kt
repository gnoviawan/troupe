package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import dev.usetroupe.android.feature.chat.transcript.TranscriptRow
import dev.usetroupe.android.feature.chat.transcript.markdown.MarkdownOptions
import dev.usetroupe.android.feature.chat.transcript.markdown.MarkdownStreamParser
import dev.usetroupe.android.feature.chat.transcript.markdown.MdCodeBlock
import dev.usetroupe.android.feature.chat.transcript.markdown.settledMarkdown
import kotlinx.coroutines.withContext

/** Fewer than the pages a [CardStore] keeps, so these do not push out the ones on screen. */
private const val AHEAD = 12

/** The key of the card at block [index] of the message [cardId]. */
internal fun cardKey(hooks: CardHooks, cardId: String, index: Int): String = "${hooks.chat}/$cardId/$index"

/**
 * Opens the cards of the newest replies among [rows] before they are scrolled to: a row that grew
 * once it is on screen would push what the reader reads out of place.
 */
@Composable
internal fun CardsAhead(rows: List<TranscriptRow>, filePathLinks: Boolean) {
    val hooks = LocalCardHooks.current ?: return
    val latest by rememberUpdatedState(rows)
    LaunchedEffect(hooks, rows.size, filePathLinks) {
        val replies = latest.asReversed().asSequence()
            .filterIsInstance<TranscriptRow.Assistant>()
            .filter { !it.streaming && "openui" in it.markdown }
        for (reply in withContext(hooks.store.compute) { replies.take(AHEAD).toList() }) {
            val blocks = withContext(hooks.store.compute) {
                settledMarkdown(reply.markdown, filePathLinks) {
                    MarkdownStreamParser(MarkdownOptions(filePathLinks = filePathLinks)).update(reply.markdown, streaming = false)
                }
            }
            blocks.forEachIndexed { index, block ->
                if (block is MdCodeBlock && isCard(block)) hooks.store.openAhead(block.code, cardKey(hooks, reply.cardId, index))
            }
        }
    }
}
