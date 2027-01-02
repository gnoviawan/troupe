package dev.usetroupe.android.feature.chat.work

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** The mockup's `login.spec.ts` edit: one import added near the top, one sleep replaced 13 lines further down. */
internal object LoginSpecDiff {
    private val oldLines = listOf(
        "import { test, expect } from '@playwright/test';",
        "import { user } from './fixtures';",
        "",
        "test('signs in', async ({ page }) => {",
        "  const email = user.email;",
        "  const password = user.password;",
        "  await page.setViewportSize({ width: 412, height: 915 });",
        "  await page.context().clearCookies();",
        "  await page.addInitScript(() => {",
        "    window.localStorage.clear();",
        "  });",
        "  page.on('console', (msg) => {",
        "    if (msg.type() === 'error') console.log(msg.text());",
        "  });",
        "  await page.route('**/api/health', (route) =>",
        "    route.fulfill({ status: 200, body: 'ok' }),",
        "  );",
        "  await expect(page).toHaveURL(/about:blank/);",
        "  await page.goto('/login');",
        "  await page.fill('#email', email);",
        "  await page.click('#submit');",
        "  await page.waitForTimeout(500);",
        "  await expect(page).toHaveTitle('Dashboard');",
        "});",
    )

    private val newLines = oldLines.subList(0, 2) +
        "import { waitForSession } from './helpers/wait-for-session';" +
        oldLines.subList(2, 21) +
        listOf(
            "",
            "  // The session cookie can land",
            "  // after the redirect on a slow",
            "  // runner, so wait for it instead",
            "  // of sleeping a fixed 500 ms.",
            "  await waitForSession(page, {",
            "    cookie: 'sid',",
            "    timeout: 5_000,",
            "  });",
            "  await page.waitForURL('**/dashboard');",
            "",
        ) +
        oldLines.subList(22, oldLines.size)

    val old = oldLines.joinToString("\n", postfix = "\n")
    val new = newLines.joinToString("\n", postfix = "\n")
}

class DiffHunksTest {
    private fun DiffHunk.types() = lines.map { it.type }

    @Test
    fun anEditFarApartSplitsIntoGitHunksWithTheUnchangedRunBetween() {
        val hunks = diffHunks(LoginSpecDiff.old, LoginSpecDiff.new)

        assertEquals(
            listOf("@@ -1,5 +1,6 @@", "@@ -19,6 +20,16 @@ test('signs in', async ({ page }) => {"),
            hunks.map { it.header },
        )
        assertEquals(listOf(0, 13), hunks.map { it.hidden.size })
        assertEquals((6..18).toList(), hunks[1].hidden.map { it.oldLine })
        assertEquals((7..19).toList(), hunks[1].hidden.map { it.newLine })

        val second = hunks[1]
        assertEquals(DiffLine(DiffLineType.Removed, "  await page.waitForTimeout(500);", oldLine = 22), second.lines[3])
        assertEquals(11, second.lines.count { it.type == DiffLineType.Added })
        assertEquals(DiffLine(DiffLineType.Context, "});", oldLine = 24, newLine = 35), second.lines.last())
    }

    @Test
    fun aNewFileIsOneHunkOfAddedLinesFromNothing() {
        val hunk = diffHunks(null, "a\nb\n").single()

        assertEquals("@@ -0,0 +1,2 @@", hunk.header)
        assertEquals(listOf(DiffLine(DiffLineType.Added, "a", newLine = 1), DiffLine(DiffLineType.Added, "b", newLine = 2)), hunk.lines)
        assertTrue(hunk.hidden.isEmpty())
    }

    @Test
    fun aDeletedOneLineFileOmitsTheCountLikeGit() {
        assertEquals("@@ -1 +0,0 @@", diffHunks("a\n", "").single().header)
    }

    @Test
    fun aReplacedLineIsARemovalThenAnAdditionInsideItsContext() {
        val hunk = diffHunks("a\nb\nc\n", "a\nB\nc\n").single()

        assertEquals("@@ -1,3 +1,3 @@", hunk.header)
        assertEquals(listOf(DiffLineType.Context, DiffLineType.Removed, DiffLineType.Added, DiffLineType.Context), hunk.types())
    }

    @Test
    fun unchangedTextHasNoHunks() {
        assertTrue(diffHunks("a\n", "a\n").isEmpty())
    }

    @Test
    fun theHunksHoldTheSameRowsTheInlineCardShows() {
        val hunks = diffHunks(LoginSpecDiff.old, LoginSpecDiff.new)
        val rows = diffLines(LoginSpecDiff.old, LoginSpecDiff.new)

        assertEquals(rows.filterNot { it.text == DIFF_FOLD }, hunks.flatMap { it.lines })
        assertEquals(hunks.size - 1, rows.count { it.text == DIFF_FOLD })
    }
}
