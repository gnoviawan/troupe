package dev.usetroupe.android.feature.projects.files

import dev.usetroupe.android.core.design.ToastMessage

/** Files tab states with the mockup's data (`t-files`, `t-push`, `t-files2`), for screenshots and previews. */
object FilesSamples {
    private fun change(path: String, word: GitWord, added: Int, removed: Int, tick: Tick = Tick.In, note: String? = null) = ChangeRowUi(
        path = path,
        name = path.substringAfterLast('/'),
        dir = path.substringBeforeLast('/', ""),
        word = word,
        added = added,
        removed = removed,
        tick = tick,
        note = note,
    )

    private val oldTheme = change("src/styles/old-theme.css", GitWord.Deleted, 0, 2, Tick.Out)

    private val six = listOf(
        change("src/pages/settings.tsx", GitWord.Modified, 86, 12),
        change("src/styles/theme.css", GitWord.Modified, 64, 20),
        change("src/ui/toggle.tsx", GitWord.Untracked, 38, 0),
        change("src/styles/tokens.ts", GitWord.Modified, 14, 4),
        change("src/hooks/use-theme.ts", GitWord.Untracked, 12, 0),
        oldTheme,
    )

    private fun folder(name: String) = FileRowUi(path = name, name = name, dir = "", isDirectory = true)

    private fun file(name: String, meta: String, git: GitMark? = null, dir: String = "") =
        FileRowUi(path = if (dir.isEmpty()) name else "$dir/$name", name = name, dir = dir, isDirectory = false, meta = meta, git = git)

    private val settingsPage = file("settings.tsx", "3.8 KB · 4m", GitMark(GitWord.Modified, 86, 12), "src/pages")

    private val root = TreeUiState(
        phase = LoadPhase.Ready,
        crumbs = listOf(Crumb("troupe-web", "")),
        rows = listOf(
            folder(".github"),
            folder("public"),
            folder("src"),
            folder("tests"),
            file("README.md", "2.1 KB · 12 Dec"),
            file("package.json", "1.4 KB · Yesterday"),
            file("tsconfig.json", "860 B · Fri"),
        ),
    )

    private val pagesCrumbs = listOf(Crumb("troupe-web", ""), Crumb("src", "src"), Crumb("pages", "src/pages"))

    private val pages = TreeUiState(
        phase = LoadPhase.Ready,
        crumbs = pagesCrumbs,
        rows = listOf(
            FileRowUi("src/pages/account", "account", "src/pages", isDirectory = true),
            file("home.tsx", "1.2 KB · Yesterday", dir = "src/pages"),
            settingsPage,
        ),
    )

    /** `t-files`: six changed files, five of them in the commit. */
    fun changes(): FilesUiState = FilesUiState(
        projectName = "troupe-web",
        segment = FilesSegment.Changes,
        changeCount = 6,
        tree = root,
        changes = ChangesUiState(
            phase = LoadPhase.Ready,
            branch = "main",
            branchLine = "main",
            rows = six,
            message = "Add dark mode to settings",
            action = GitAction.Commit(enabled = true),
        ),
    )

    private fun FilesUiState.with(edit: ChangesUiState.() -> ChangesUiState) = copy(changes = changes.edit())

    /** `t-push`: one file left and one commit ahead, so the button pushes. */
    fun push(): FilesUiState = changes().copy(changeCount = 1).with {
        copy(
            branchLine = "main, 1 ahead",
            rows = listOf(oldTheme.copy(tick = Tick.In)),
            message = "",
            action = GitAction.Push("Push 1", "Push 1 commit", enabled = true),
        )
    }

    /** `t-files2`, before its menu opens. */
    fun files(): FilesUiState = changes().copy(segment = FilesSegment.Files)

    /** `t-commit2`: the commit is done and says so. */
    fun committed(): FilesUiState = push().copy(toast = ToastMessage(1, "Committed to main"))

    fun clean(): FilesUiState = changes().copy(changeCount = 0).with { copy(rows = emptyList(), message = "", action = null) }

    fun cleanToPush(): FilesUiState = push().copy(changeCount = 0).with { copy(rows = emptyList()) }

    /** Files as an agent leaves them after a big change, with names long enough to need an ellipsis. */
    fun many(): FilesUiState = changes().copy(changeCount = 200).with {
        copy(
            message = "",
            action = GitAction.Commit(enabled = false),
            rows = List(200) { i ->
                when (i % 4) {
                    0 -> change("src/features/billing/components/InvoiceDownloadButton$i.tsx", GitWord.Modified, 1200 + i, 340)
                    1 -> change("src/features/billing/hooks/use-invoice-$i.ts", GitWord.Untracked, i, 0)
                    2 -> change("tests/billing/invoice-$i.test.ts", GitWord.Renamed, 0, 0)
                    else -> change("docs/old/billing-$i.md", GitWord.Deleted, 0, i, Tick.Out)
                }
            },
        )
    }

    /** What a person staged on the computer stands: a file staged in part, one renamed, one left out, a nested repository. */
    fun staged(): FilesUiState = changes().copy(changeCount = 5).with {
        copy(
            rows = listOf(
                change("src/pages/settings.tsx", GitWord.Modified, 40, 2, Tick.Part, "staged in part"),
                change("src/styles/theme.css", GitWord.Modified, 64, 20),
                change("src/ui/primary-button.tsx", GitWord.Renamed, 0, 0, note = "old and new name go in together").copy(canTick = false),
                change("src/ui/toggle.tsx", GitWord.Untracked, 38, 0, Tick.Out),
                change("vendor/icons/", GitWord.Untracked, 0, 0, Tick.Out, "its own repository").copy(name = "icons", dir = "vendor", canTick = false),
            ),
        )
    }

    /** The title and its description, typed in the one field. */
    fun longMessage(): FilesUiState = changes().with {
        copy(
            message = "Add dark mode to settings\n\nThe switch follows the system until a person picks a side. " +
                "The colours come from tokens.ts, so the old theme file can go.",
        )
    }

    fun committing(): FilesUiState = changes().with { copy(busy = GitBusy.Committing) }

    /** Someone else pushed first. */
    fun pushRejected(): FilesUiState = push().with {
        copy(trouble = GitTrouble("Origin has commits that main does not have. Pull them on Studio, then push again.", GitHelp.Terminal))
    }

    /** A hook of the repository refused the commit, at length. */
    fun commitRefused(): FilesUiState = changes().with {
        copy(trouble = GitTrouble("Couldn't commit.\npre-commit: lint failed\nsrc/pages/settings.tsx\n  12:3 error 'theme' is assigned a value but never used\n  40:9 error Missing return type"))
    }

    /** The computer is away: what was read last stays. */
    fun away(): FilesUiState = changes().copy(away = true)

    fun awayFiles(): FilesUiState = files().copy(away = true)

    fun awayBeforeReading(): FilesUiState = FilesUiState(projectName = "troupe-web", away = true)

    fun readOnly(): FilesUiState = changes().copy(readOnlyReason = "This computer lets this phone read files, not change them.")

    fun folder(): FilesUiState = files().copy(tree = pages)

    fun fileActions(): FilesUiState = files().copy(tree = pages.copy(actions = settingsPage))

    fun deleteConfirm(): FilesUiState = files().copy(tree = pages.copy(confirmDelete = settingsPage))

    fun branchSheet(): FilesUiState = changes().with {
        copy(
            branchSheet = BranchSheetUi(
                current = "main",
                upstream = "2 ahead of origin",
                local = listOf("main", "feat/settings-layout", "release/0.7"),
                remoteCount = 12,
                loading = false,
            ),
        )
    }

    fun loading(): FilesUiState = FilesUiState(projectName = "troupe-web")

    fun emptyFolder(): FilesUiState = files().copy(tree = TreeUiState(phase = LoadPhase.Ready, crumbs = pagesCrumbs))

    fun failed(): FilesUiState = files().copy(
        tree = TreeUiState(phase = LoadPhase.Failed("Couldn't read this folder. The computer said permission denied."), crumbs = pagesCrumbs),
    )

    fun noProject(): FilesUiState = FilesUiState(
        tree = TreeUiState(phase = LoadPhase.NoProject),
        changes = ChangesUiState(phase = LoadPhase.NoProject),
    )

    fun noFolder(): FilesUiState = FilesUiState(
        tree = TreeUiState(phase = LoadPhase.NoFolder),
        changes = ChangesUiState(phase = LoadPhase.NoFolder),
    )
}
