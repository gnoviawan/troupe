package dev.usetroupe.android.feature.settings.connectors

import java.util.Base64

/** Logos as the computer sends them. */
internal object ConnectorLogos {
    private fun svg(shape: String): String {
        val text = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor">$shape</svg>"""
        return "data:image/svg+xml;base64," + Base64.getEncoder().encodeToString(text.toByteArray())
    }

    val linear = svg("""<path d="M2 14 10 22A10 10 0 0 1 2 14ZM2 10 14 22 17 21 3 7ZM5 4.500 19.500 19A10 10 0 0 0 5 4.500Z"/>""")
    val github = svg("""<path d="M12 2a10 10 0 0 0-3 19.500v-3c-3 .5-3.500-2-3.500-2l2-.5s.5 1.500 2 1V16c-4-.5-5-4.500-2.500-7 0-1 0-2 .5-3l2.500 1a9 9 0 0 1 4 0l2.500-1c.5 1 .5 2 .5 3 2.500 2.500 1.500 6.500-2.500 7v5.500A10 10 0 0 0 12 2Z"/>""")
    val sentry = svg("""<path fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" d="M12 3 21 20h-4a9 9 0 0 0-7-9M3 20 7 13a5 5 0 0 1 3 7Z"/>""")
    val supabase = svg("""<path d="M13 2v8h8L11 22v-8H3Z"/>""")
    val notion = svg("""<path fill="none" stroke="currentColor" stroke-width="2" d="M4 4h13l3 3v13H7l-3-3ZM9 16V9l6 7V9"/>""")
}
