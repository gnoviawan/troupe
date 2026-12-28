package dev.usetroupe.android.ui

import dev.usetroupe.android.session.SessionPort
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map

/** A project is chosen, and the computer keeps no folder for it. */
@OptIn(ExperimentalCoroutinesApi::class)
internal val SessionPort.folderless: Flow<Boolean>
    get() = workspace.flatMapLatest { workspace ->
        workspace?.projects?.map { all -> all.projects.any { it.id == all.activeProjectId && it.path == null } } ?: flowOf(false)
    }.distinctUntilChanged()
