package dev.usetroupe.android.feature.chat.connectors

import dev.usetroupe.android.feature.chat.composer.AddPage
import dev.usetroupe.android.feature.chat.composer.AssistLocal
import dev.usetroupe.android.feature.chat.composer.ComposerAssist
import dev.usetroupe.android.feature.chat.composer.MenuFakes
import java.util.Base64

/** The connectors of the mockup's Studio, with logos as the computer sends them. */
internal object ConnectorFakes {
    private fun svg(shape: String): String {
        val text = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor">$shape</svg>"""
        return "data:image/svg+xml;base64," + Base64.getEncoder().encodeToString(text.toByteArray())
    }

    private val linear = svg("""<path d="M2 14 10 22A10 10 0 0 1 2 14ZM2 10 14 22 17 21 3 7ZM5 4.500 19.500 19A10 10 0 0 0 5 4.500Z"/>""")
    private val github = svg("""<path d="M12 2a10 10 0 0 0-3 19.500v-3c-3 .5-3.500-2-3.500-2l2-.5s.5 1.500 2 1V16c-4-.5-5-4.500-2.500-7 0-1 0-2 .5-3l2.500 1a9 9 0 0 1 4 0l2.500-1c.5 1 .5 2 .5 3 2.500 2.500 1.500 6.500-2.500 7v5.500A10 10 0 0 0 12 2Z"/>""")
    private val sentry = svg("""<path fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" d="M12 3 21 20h-4a9 9 0 0 0-7-9M3 20 7 13a5 5 0 0 1 3 7Z"/>""")
    private val supabase = svg("""<path d="M13 2v8h8L11 22v-8H3Z"/>""")
    private val notion = svg("""<path fill="none" stroke="currentColor" stroke-width="2" d="M4 4h13l3 3v13H7l-3-3ZM9 16V9l6 7V9"/>""")

    fun row(name: String, on: Boolean = true, status: ConnectorStatusUi? = null, logo: String? = null) =
        ConnectorRowUi("id-${name.lowercase()}", name, on, logo, status)

    val rows = listOf(
        row("Linear", logo = linear),
        row("GitHub", logo = github),
        row("Sentry", logo = sentry),
        row("Supabase", logo = supabase),
        row("Notion", on = false, logo = notion),
        row("Design files", on = false),
    )

    fun state(rows: List<ConnectorRowUi> = this.rows, chat: ChatConnectorsUi? = null) = ConnectorsUiState(ConnectorListUi.Ready(rows), chat)

    /** The computer says how each one does: the broken ones are first. */
    val known = listOf(
        rows[2].copy(status = ConnectorStatusUi.NeedsSignIn()),
        rows[3].copy(status = ConnectorStatusUi.Unreachable),
        rows[0].copy(status = ConnectorStatusUi.Works(24)),
        rows[1].copy(status = ConnectorStatusUi.Works(41)),
        rows[4],
        rows[5],
    )

    val add: ComposerAssist = MenuFakes.add.copy(connectors = state())

    fun page(state: ConnectorsUiState, of: ComposerAssist = MenuFakes.add): ComposerAssist =
        of.copy(connectors = state, local = AssistLocal(page = AddPage.Connectors))
}
