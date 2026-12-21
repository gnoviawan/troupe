package dev.usetroupe.android.feature.projects.files

import dev.usetroupe.android.feature.projects.shell.ProjectColor
import dev.usetroupe.android.feature.projects.shell.ProjectEntry

/** Files tab states matching the approved mockup frames, for screenshots and previews. */
object FilesSamples {
    val project = ProjectEntry(id = "p-web", name = "troupe-web", color = ProjectColor.Blue, isCurrent = true)

    private const val DIR = "src/settings"

    private val crumbs = listOf(
        Crumb(label = "troupe-web", path = ""),
        Crumb(label = "src", path = "src"),
        Crumb(label = "settings", path = DIR),
    )

    private fun folder(name: String) = FileRowUi(path = "$DIR/$name", name = name, dir = DIR, isDirectory = true)

    private fun file(name: String, meta: String, git: GitMark? = null) =
        FileRowUi(path = "$DIR/$name", name = name, dir = DIR, isDirectory = false, meta = meta, git = git)

    val darkModeToggle = file("DarkModeToggle.tsx", "1.2 KB · just now", GitMark(GitWord.Added, added = 42))
    val settingsPage = file("SettingsPage.tsx", "3.8 KB · 4m ago", GitMark(GitWord.Modified, added = 18, removed = 4))
    val components = folder("components")

    private val rows = listOf(
        components,
        folder("hooks"),
        darkModeToggle,
        settingsPage,
        file("theme.ts", "860 B · yesterday"),
        file("index.ts", "312 B · 3 days ago"),
        file("settings.css", "1.4 KB · last week"),
    )

    private val tree = TreeUiState(phase = LoadPhase.Ready, crumbs = crumbs, rows = rows)

    private val stagedToggle = ChangeRowUi(
        path = "$DIR/DarkModeToggle.tsx",
        name = "DarkModeToggle.tsx",
        dir = DIR,
        word = GitWord.Added,
        added = 42,
        staged = true,
    )

    private val unstagedPage = ChangeRowUi(
        path = "$DIR/SettingsPage.tsx",
        name = "SettingsPage.tsx",
        dir = DIR,
        word = GitWord.Modified,
        added = 18,
        removed = 4,
        staged = false,
    )

    private val workingTree = ChangesUiState(
        phase = LoadPhase.Ready,
        branch = "main",
        upstream = "2 ahead of origin",
        staged = listOf(stagedToggle),
        unstaged = listOf(unstagedPage),
        summary = "Add a dark mode toggle to settings",
        commit = CommitButton(label = "Commit to main", enabled = true),
        push = PushButton(label = "Push 2", enabled = true),
    )

    /** `f-files`. */
    fun files(): FilesUiState = FilesUiState(
        projectName = project.name,
        segment = FilesSegment.Files,
        changeCount = 2,
        tree = tree,
        changes = workingTree,
    )

    /** `f-file-actions`: the actions of SettingsPage.tsx. */
    fun fileActions(): FilesUiState = files().copy(tree = tree.copy(actions = settingsPage))

    fun deleteConfirm(): FilesUiState = files().copy(tree = tree.copy(confirmDelete = settingsPage))

    /** `f-changes`. */
    fun changes(): FilesUiState = files().copy(segment = FilesSegment.Changes)

    /** `f-branch`. */
    fun branchSheet(): FilesUiState = changes().copy(
        changes = workingTree.copy(
            branchSheet = BranchSheetUi(
                current = "main",
                upstream = "2 ahead of origin",
                local = listOf("main", "feat/settings-layout", "release/0.7"),
                remoteCount = 12,
                loading = false,
            ),
        ),
    )

    fun loading(): FilesUiState = FilesUiState(projectName = project.name)

    fun empty(): FilesUiState = files().copy(
        tree = TreeUiState(
            phase = LoadPhase.Ready,
            crumbs = crumbs + Crumb(label = "hooks", path = "$DIR/hooks"),
        ),
    )

    fun failed(): FilesUiState = files().copy(
        tree = TreeUiState(
            phase = LoadPhase.Failed("Couldn't read this folder. The computer said permission denied."),
            crumbs = crumbs,
        ),
    )

    fun noProject(): FilesUiState = FilesUiState(
        tree = TreeUiState(phase = LoadPhase.NoProject),
        changes = ChangesUiState(phase = LoadPhase.NoProject),
    )

    /** Everything is committed; the two commits still wait to be pushed. */
    fun clean(): FilesUiState = changes().copy(
        changeCount = 0,
        changes = workingTree.copy(
            staged = emptyList(),
            unstaged = emptyList(),
            summary = "",
            commit = CommitButton(label = "Commit to main", enabled = false),
        ),
    )

    fun readOnly(): FilesUiState = files().copy(readOnlyReason = "This computer lets this phone read files, not change them.")
}
