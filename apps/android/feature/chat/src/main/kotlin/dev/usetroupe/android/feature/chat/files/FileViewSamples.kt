package dev.usetroupe.android.feature.chat.files

import dev.usetroupe.android.feature.chat.work.ChangedFileStatus
import dev.usetroupe.android.feature.chat.work.DiffLine
import dev.usetroupe.android.feature.chat.work.DiffLineType

/** File viewer states that match the mockups (`f-viewer`, `f-markdown`, `f-editor`, `f-conflict`). */
object FileViewSamples {
    private val SETTINGS_TSX = """
        import { useState } from 'react';
        import { DarkModeToggle } from './DarkModeToggle';
        import { useTheme } from '../hooks/useTheme';
        import './settings.css';

        export function SettingsPage() {
          const { theme, setTheme } = useTheme();
          const [saved, setSaved] = useState(false);

          return (
            <section className="settings">
              <h1>Settings</h1>
              <DarkModeToggle
                value={theme === 'dark'}
                onChange={(on) =>
                  setTheme(on ? 'dark' : 'light')}
              />
              <button onClick={() =>
                setSaved(true)}>
                Save
              </button>
              {saved && <p>Saved</p>}
            </section>
          );
        }

    """.trimIndent()

    private val README_MD = """
        # troupe-web

        The web client for Troupe. It talks to the host over `/ws` and renders chats, terminals and files.

        ## Getting started

        ```bash
        bun install
        bun run dev
        ```

        Open [http://localhost:5173](http://localhost:5173). See [docs/setup.md](docs/setup.md) for the host.

        ## Scripts

        | Script | What it does |
        | --- | --- |
        | `dev` | Vite dev server |
        | `test` | Unit and e2e tests |
        | `lint` | Biome check |

        ## Before a release

        - [x] Update CHANGELOG.md
        - [ ] Run the e2e suite twice

    """.trimIndent()

    private val THEME_TS = """
        export type Theme = 'light' | 'dark';

        export const themes = {
          light: { bg: '#fff', fg: '#111' },
          dark: { bg: '#000', fg: '#eee' },
        };

        export function nextTheme(t: Theme) {
          return t === 'dark' ? 'light' : 'dark';
        }

        export const DEFAULT_THEME: Theme = 'dark';

    """.trimIndent()

    private val THEME_DRAFT = THEME_TS.replace("DEFAULT_THEME: Theme = 'dark'", "DEFAULT_THEME: Theme = 'light'")

    val viewer = FileViewUiState(
        path = "troupe-web/src/settings/SettingsPage.tsx",
        name = "SettingsPage.tsx",
        folder = "troupe-web/src/settings",
        body = FileBody.Text(SETTINGS_TSX, language = "tsx", markdown = false),
        git = FileGitStrip(ChangedFileStatus.Modified, added = 18, removed = 4, staged = false),
    )

    val viewerNoWrap = viewer.copy(wrap = false)

    val markdownPreview = FileViewUiState(
        path = "troupe-web/README.md",
        name = "README.md",
        folder = "troupe-web",
        body = FileBody.Text(README_MD, language = "markdown", markdown = true),
        mode = MarkdownMode.Preview,
    )

    val markdownSource = markdownPreview.copy(mode = MarkdownMode.Source)

    private val theme = FileViewUiState(
        path = "troupe-web/src/theme.ts",
        name = "theme.ts",
        folder = "troupe-web/src",
        body = FileBody.Text(THEME_TS, language = "ts", markdown = false),
    )

    val editor = theme.copy(editor = EditorUi(draft = THEME_DRAFT, save = SaveState.Dirty, canUndo = true))

    val conflict = theme.copy(
        editor = EditorUi(
            draft = THEME_DRAFT,
            save = SaveState.Dirty,
            canUndo = true,
            conflict = ConflictUi(
                computer = "Studio",
                theirs = listOf(
                    DiffLine(DiffLineType.Removed, "…= 'light' | 'dark';", oldLine = 1),
                    DiffLine(DiffLineType.Added, "…= 'light' | 'dark' | 'system';", newLine = 1),
                ),
                theirsLine = 1,
                mine = listOf(
                    DiffLine(DiffLineType.Removed, "DEFAULT_THEME: Theme = 'dark';", oldLine = 12),
                    DiffLine(DiffLineType.Added, "DEFAULT_THEME: Theme = 'light';", newLine = 12),
                ),
                mineLine = 12,
            ),
        ),
    )

    val leaveConfirm = theme.copy(editor = EditorUi(draft = THEME_DRAFT, save = SaveState.Dirty, canUndo = true, confirmLeave = true))

    val unsupported = FileViewUiState(
        path = "troupe-web/public/logo.png",
        name = "logo.png",
        folder = "troupe-web/public",
        body = FileBody.Unsupported(
            headline = "This file can't be shown",
            detail = "logo.png is a binary file. Open it on Studio to see it.",
        ),
    )

    val loading = FileViewUiState(
        path = "troupe-web/src/App.tsx",
        name = "App.tsx",
        folder = "troupe-web/src",
    )
}
