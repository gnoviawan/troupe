package dev.usetroupe.android.ui

import dev.usetroupe.android.feature.settings.SettingsLink
import dev.usetroupe.android.feature.settings.SettingsRow
import dev.usetroupe.android.session.HostWorkspace
import dev.usetroupe.android.session.LinkState
import dev.usetroupe.android.session.SessionPort
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.catch
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.emitAll
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.onEach
import kotlinx.coroutines.flow.onStart

/**
 * What a row of the computer says: null when this computer cannot do it (no row), a [SettingsRow]
 * without a value while it is not known.
 */
typealias ComputerRowSource = (HostWorkspace) -> Flow<SettingsRow?>

/**
 * The rows of the computer in use. Every source is read again after a reconnect; until it answers,
 * and while the computer is away, a row shows what that computer said last.
 */
@OptIn(ExperimentalCoroutinesApi::class)
internal class ComputerRows(sessions: SessionPort, private val sources: Map<SettingsLink, ComputerRowSource>) {
    private val said = mutableMapOf<Pair<String, SettingsLink>, SettingsRow?>()

    val values: Flow<Map<SettingsLink, SettingsRow>> =
        combine(sessions.workspace, sessions.links) { ws, links -> ws to (links[ws?.hostId] is LinkState.Connected) }
            .distinctUntilChanged()
            .flatMapLatest { (ws, connected) ->
                if (ws == null) flowOf(emptyMap()) else together(sources.mapValues { (link, source) -> row(ws, link, source, connected) })
            }

    private fun row(ws: HostWorkspace, link: SettingsLink, source: ComputerRowSource, connected: Boolean): Flow<SettingsRow?> {
        val key = ws.hostId to link
        val last = said.getOrElse(key) { SettingsRow() }
        if (!connected) return flowOf(last)
        return flow { emitAll(source(ws)) }
            .catch { emit(SettingsRow()) }
            .onEach { said[key] = it }
            .onStart { emit(last) }
    }
}

/** The rows of this phone, without a value until there is one. */
internal fun phoneRows(sources: Map<SettingsLink, Flow<SettingsRow?>>): Flow<Map<SettingsLink, SettingsRow>> =
    together(sources.mapValues { (_, source) -> source.onStart { emit(SettingsRow()) } })

private fun together(rows: Map<SettingsLink, Flow<SettingsRow?>>): Flow<Map<SettingsLink, SettingsRow>> {
    if (rows.isEmpty()) return flowOf(emptyMap())
    return combine(rows.map { (link, row) -> row.map { link to it } }) { shown ->
        shown.mapNotNull { (link, row) -> row?.let { link to it } }.toMap()
    }
}
