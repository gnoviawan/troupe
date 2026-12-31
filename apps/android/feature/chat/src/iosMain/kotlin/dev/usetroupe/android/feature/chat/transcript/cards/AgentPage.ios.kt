package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.runtime.Composable

/** The iPhone app does not run an agent's page yet; the card says that it cannot. */
@Composable
internal actual fun rememberAgentPages(): AgentPages = NoPages

private val NoPages = AgentPages { _, _, _, _ -> throw UnsupportedOperationException("No web view for an agent's page") }
