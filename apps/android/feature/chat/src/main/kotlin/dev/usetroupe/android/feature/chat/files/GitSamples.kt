package dev.usetroupe.android.feature.chat.files

import dev.usetroupe.android.feature.chat.work.ChangedFileStatus
import dev.usetroupe.android.feature.chat.work.DiffLine
import dev.usetroupe.android.feature.chat.work.DiffLineType

/** Search, history and commit states matching the mockup screens, for previews and screenshots. */
object GitSamples {
    val search = FileSearchUiState(
        query = "darkmode",
        files = listOf(
            SearchFileHitUi("src/settings/DarkModeToggle.tsx", "DarkModeToggle.tsx", "src/settings", ChangedFileStatus.Added),
            SearchFileHitUi("src/hooks/useDarkMode.ts", "useDarkMode.ts", "src/hooks"),
        ),
        text = listOf(
            SearchTextHitUi(
                "src/settings/SettingsPage.tsx",
                "SettingsPage.tsx",
                "src/settings",
                listOf(SearchLineUi(2, "import { DarkModeToggle } from './DarkModeToggle';"), SearchLineUi(13, "      <DarkModeToggle")),
            ),
            SearchTextHitUi(
                "src/settings/DarkModeToggle.tsx",
                "DarkModeToggle.tsx",
                "src/settings",
                listOf(
                    SearchLineUi(1, "import { useDarkMode } from '../hooks/useDarkMode';"),
                    SearchLineUi(3, "export function DarkModeToggle({"),
                    SearchLineUi(18, "export default DarkModeToggle;"),
                ),
            ),
            SearchTextHitUi(
                "src/hooks/useDarkMode.ts",
                "useDarkMode.ts",
                "src/hooks",
                listOf(SearchLineUi(1, "export function useDarkMode() {")),
            ),
        ),
        matchCount = 6,
    )

    val searchEmpty = FileSearchUiState()

    val searchLoading = FileSearchUiState(query = "darkmode", searching = true)

    val searchNoResults = FileSearchUiState(query = "darkmood")

    val searchError = FileSearchUiState(query = "darkmode", error = "Could not search this checkout: the computer went offline.")

    val history = HistoryUiState(
        subtitle = "troupe-web",
        loading = false,
        rows = listOf(
            CommitRowUi("e7d2b10c5a9f", "e7d2b10", "Write the release notes for 0.7", "GN", "1h", refs = listOf("main"), isHead = true),
            CommitRowUi("4b19c03e81d2", "4b19c03", "Bump version to 0.7.0", "GN", "3h"),
            CommitRowUi("9a0e6f7b3c41", "9a0e6f7", "Merge pull request #126 from gn/settings-layout", "GN", "1d", refs = listOf("origin/main")),
            CommitRowUi("2c8d4e1f0a77", "2c8d4e1", "Move settings into their own page", "Ayu Lestari", "1d"),
            CommitRowUi("51ab3f2d9e08", "51ab3f2", "Fix a typo in the README", "GN", "2d"),
            CommitRowUi("3d9f0aa6b2c5", "3d9f0aa", "Split the login form into steps", "Ayu Lestari", "4d"),
            CommitRowUi("8e07c9d4f1b3", "8e07c9d", "Add the upload size check", "Bima Putra", "5d"),
        ),
        footer = "Showing the latest 200",
        canLoadMore = true,
    )

    val historySearching = history.copy(searching = true, query = "release")

    val historyLoading = HistoryUiState(subtitle = "troupe-web")

    val historyEmpty = HistoryUiState(
        subtitle = "troupe-web",
        loading = false,
        empty = "This branch has no commits yet. Commits show up here once you make the first one.",
    )

    val historyError = HistoryUiState(subtitle = "troupe-web", loading = false, error = "Could not read Git history: not a git repository.")

    val commit = CommitUiState(
        hash = "e7d2b10c5a9f3e2d1b0a",
        subtitle = "troupe-web · main",
        loading = false,
        subject = "Write the release notes for 0.7",
        body = "Summarise what changed in 0.7 for users, newest first, and point the changelog at the full notes.",
        author = "GN",
        time = "1h ago",
        parent = "4b19c03e81d2",
        files = listOf(
            CommitFileUi("docs/releases/0.7.md", null, "0.7.md", "docs/releases", ChangedFileStatus.Added, 28, 0),
            CommitFileUi("CHANGELOG.md", null, "CHANGELOG.md", "", ChangedFileStatus.Modified, 3, 1),
        ),
        added = 31,
        removed = 1,
        expanded = "CHANGELOG.md",
        expandedLines = listOf(
            DiffLine(DiffLineType.Context, "# Changelog", oldLine = 1, newLine = 1),
            DiffLine(DiffLineType.Context, "", oldLine = 2, newLine = 2),
            DiffLine(DiffLineType.Removed, "## Unreleased", oldLine = 3),
            DiffLine(DiffLineType.Added, "## 0.7.0 (2026-12-20)", newLine = 3),
            DiffLine(DiffLineType.Added, "", newLine = 4),
            DiffLine(DiffLineType.Added, "See docs/releases/0.7.md for the full notes.", newLine = 5),
        ),
    )

    val commitCopied = commit.copy(copied = true, expanded = null, expandedLines = null)

    val commitLoading = CommitUiState(hash = "e7d2b10c5a9f3e2d1b0a", subtitle = "troupe-web · main")

    val commitError = CommitUiState(
        hash = "e7d2b10c5a9f3e2d1b0a",
        subtitle = "troupe-web · main",
        loading = false,
        error = "Could not read this commit: it is not in this checkout.",
    )
}
