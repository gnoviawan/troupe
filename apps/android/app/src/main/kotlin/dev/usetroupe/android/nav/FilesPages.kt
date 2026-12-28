package dev.usetroupe.android.nav

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import dev.usetroupe.android.feature.chat.files.CommitScreen
import dev.usetroupe.android.feature.chat.files.FileSearchScreen
import dev.usetroupe.android.feature.chat.files.FileViewScreen
import dev.usetroupe.android.feature.chat.files.HistoryScreen
import dev.usetroupe.android.feature.chat.work.FileDiffEvent
import dev.usetroupe.android.feature.chat.work.FileDiffScreen
import dev.usetroupe.android.feature.projects.files.FilesScreen
import dev.usetroupe.android.feature.projects.shell.ShellEvent
import dev.usetroupe.android.feature.projects.shell.ShellUiState
import dev.usetroupe.android.feature.projects.shell.Tab
import dev.usetroupe.android.feature.projects.shell.scope
import dev.usetroupe.android.ui.FilesNav
import dev.usetroupe.android.ui.FilesViewModel
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/** The Files tab's pages: the viewer, search, and what Git changed. */
sealed interface FilesRoute : Route {
    override val inWorkspace: Boolean get() = true

    /** A file of the Files tab's checkout in the viewer; [line] is where a search hit or link points. */
    data class FileView(val path: String, val line: Int? = null) : FilesRoute

    data object FileSearch : FilesRoute

    /** A changed file's diff from the Changes segment; [path] is relative to the repository root. */
    data class GitDiff(val path: String, val staged: Boolean) : FilesRoute

    data object GitHistory : FilesRoute

    data class Commit(val hash: String) : FilesRoute

    data class CommitDiff(val hash: String, val path: String) : FilesRoute
}

internal val filesScreens = listOf(
    screen<FilesRoute.FileView>("file", { parts(it.path, it.line?.toString().orEmpty()) }) { saved ->
        split(saved, 2)?.let { (path, line) -> FilesRoute.FileView(path, line.toIntOrNull()) }
    },
    screen("file-search", FilesRoute.FileSearch),
    screen<FilesRoute.GitDiff>("git-diff", { parts(it.path, it.staged.toString()) }) { saved ->
        split(saved, 2)?.let { (path, staged) -> FilesRoute.GitDiff(path, staged == "true") }
    },
    screen("git-history", FilesRoute.GitHistory),
    screen<FilesRoute.Commit>("commit", { it.hash }) { hash -> hash.ifEmpty { null }?.let(FilesRoute::Commit) },
    screen<FilesRoute.CommitDiff>("commit-diff", { parts(it.hash, it.path) }) { saved ->
        split(saved, 2)?.let { (hash, path) -> FilesRoute.CommitDiff(hash, path) }
    },
)

@Composable
internal fun FilesPage(app: NavScope, route: FilesRoute) {
    val files = app.vms.files
    when (route) {
        is FilesRoute.FileView -> FileViewPane(files, route)
        FilesRoute.FileSearch -> {
            val state by files.search.collectAsStateWithLifecycle()
            FileSearchScreen(state, files::onSearch)
        }
        FilesRoute.GitHistory -> {
            LaunchedEffect(Unit) { files.loadHistory() }
            val state by files.history.collectAsStateWithLifecycle()
            HistoryScreen(state, files::onHistory)
        }
        is FilesRoute.Commit -> CommitPane(files, route.hash)
        is FilesRoute.GitDiff -> GitDiffPane(files, route) { event ->
            when (event) {
                FileDiffEvent.Back -> app.nav.pop()
                is FileDiffEvent.Open -> app.nav.replaceTop(FilesRoute.GitDiff(event.path, files.showsStaged(event.path)))
            }
        }
        is FilesRoute.CommitDiff -> CommitDiffPane(files, route) { event ->
            when (event) {
                FileDiffEvent.Back -> app.nav.pop()
                is FileDiffEvent.Open -> app.nav.replaceTop(route.copy(path = event.path))
            }
        }
    }
}

@Composable
internal fun FilesTab(app: NavScope, shell: ShellUiState, tabBar: @Composable () -> Unit) {
    LaunchedEffect(Unit) { app.vms.files.open() }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(lifecycle) { lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) { app.vms.files.follow() } }
    val files by app.vms.files.state.collectAsStateWithLifecycle()
    FilesScreen(state = files, scope = shell.scope(Tab.Files), onEvent = app.vms.files::onEvent, tabBar = tabBar)
}

internal fun CoroutineScope.collectFiles(app: NavScope) {
    launch {
        app.vms.files.nav.collect { nav ->
            when (nav) {
                is FilesNav.OpenFile -> app.nav.openOn(Tab.Files, FilesRoute.FileView(nav.path, nav.line))
                FilesNav.OpenSearch -> app.nav.openOn(Tab.Files, FilesRoute.FileSearch)
                FilesNav.OpenHistory -> app.nav.openOn(Tab.Files, FilesRoute.GitHistory)
                is FilesNav.OpenChange -> app.nav.openOn(Tab.Files, FilesRoute.GitDiff(nav.path, nav.staged))
                is FilesNav.OpenCommit -> app.nav.openOn(Tab.Files, FilesRoute.Commit(nav.hash))
                is FilesNav.OpenCommitDiff -> app.nav.openOn(Tab.Files, FilesRoute.CommitDiff(nav.hash, nav.path))
                FilesNav.BranchChanged -> app.vms.shell.tick()
                FilesNav.OpenProjects -> app.vms.shell.onEvent(ShellEvent.OpenScope(Tab.Files))
                FilesNav.Back -> app.nav.editTab(Tab.Files, BackStack::pop)
                is FilesNav.Mention -> {
                    app.vms.launcher.mention(nav.projectId, nav.file)
                    app.nav.openLauncher(nav.projectId)
                }
                is FilesNav.Copy -> app.copy(nav.text)
                is FilesNav.OpenUrl -> app.openUrl(nav.url)
                is FilesNav.OpenTerminal -> {
                    app.nav.selectTab(Tab.Terminal)
                    app.vms.terminal.openHere(nav.cwd)
                }
            }
        }
    }
}

/** A file of the Files tab in the viewer and editor; back while editing asks the editor first. */
@Composable
private fun FileViewPane(files: FilesViewModel, route: FilesRoute.FileView) {
    val flow = remember(route) { files.file(route.path, route.line) }
    val state by flow.collectAsStateWithLifecycle(initialValue = null)
    val s = state
    if (s == null) {
        Blank()
        return
    }
    FileViewScreen(s, { files.onFile(route.path, it) })
}

@Composable
private fun CommitPane(files: FilesViewModel, hash: String) {
    val flow = remember(hash) { files.commit(hash) }
    val state by flow.collectAsStateWithLifecycle(initialValue = null)
    val s = state
    if (s == null) {
        Blank()
        return
    }
    CommitScreen(s, { files.onCommit(hash, it) })
}

@Composable
private fun GitDiffPane(files: FilesViewModel, route: FilesRoute.GitDiff, onEvent: (FileDiffEvent) -> Unit) {
    val flow = remember(route) { files.gitDiff(route.path, route.staged) }
    val state by flow.collectAsStateWithLifecycle(initialValue = null)
    FileDiffScreen(path = route.path, state = state, onEvent = onEvent)
}

@Composable
private fun CommitDiffPane(files: FilesViewModel, route: FilesRoute.CommitDiff, onEvent: (FileDiffEvent) -> Unit) {
    val flow = remember(route) { files.commitDiff(route.hash, route.path) }
    val state by flow.collectAsStateWithLifecycle(initialValue = null)
    FileDiffScreen(path = route.path, state = state, onEvent = onEvent)
}
