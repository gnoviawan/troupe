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
 * when it fails, and while the computer is away, a row shows what that computer said last, or stays
 * away when it said it cannot do it. A row that is [SettingsLink.ofProject] too is asked and remembered per project.
 */
@OptIn(ExperimentalCoroutinesApi::class)
internal class ComputerRows(sessions: SessionPort, private val sources: Map<SettingsLink, ComputerRowSource>) {
    private val said = mutableMapOf<Triple<String, SettingsLink, String?>, SettingsRow>()
    private val cannot = mutableSetOf<Pair<String, SettingsLink>>()

    val values: Flow<Map<SettingsLink, SettingsRow>> =
        combine(sessions.workspace, sessions.links) { ws, links -> ws to (links[ws?.hostId] is LinkState.Connected) }
            .distinctUntilChanged()
            .flatMapLatest { (ws, connected) ->
                if (ws == null) return@flatMapLatest flowOf(emptyMap())
                together(
                    sources.mapValues { (link, source) ->
                        if (!link.ofProject) {
                            row(ws, link, null, source.takeIf { connected })
                        } else {
                            ws.projects.map { it.loaded to it.activeProject?.path }.distinctUntilChanged()
                                .flatMapLatest { (loaded, folder) -> row(ws, link, folder, source.takeIf { connected && loaded }) }
                        }
                    },
                )
            }

    /** @param source null while there is nobody to ask */
    private fun row(ws: HostWorkspace, link: SettingsLink, folder: String?, source: ComputerRowSource?): Flow<SettingsRow?> {
        val row = ws.hostId to link
        val about = Triple(ws.hostId, link, folder)
        fun last() = if (row in cannot) null else said[about] ?: SettingsRow()
        if (source == null) return flowOf(last())
        return flow { emitAll(source(ws)) }
            .catch { emit(SettingsRow()) }
            // "Not known" is no news: a read that failed leaves what this computer said last.
            .map { if (it == SettingsRow()) last() else it }
            .onEach { answer ->
                if (answer == null) {
                    cannot += row
                } else {
                    cannot -= row
                    said[about] = answer
                }
            }
            .onStart { emit(last()) }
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
