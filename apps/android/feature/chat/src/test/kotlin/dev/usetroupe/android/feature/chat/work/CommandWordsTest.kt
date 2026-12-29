package dev.usetroupe.android.feature.chat.work

import org.junit.Assert.assertEquals
import org.junit.Test

class CommandWordsTest {
    @Test
    fun aCommandReadsAsWhatItIsFor() {
        val words = listOf(
            "git add src/settings" to "Running git",
            "bun test login" to "Running tests",
            "bun run lint" to "Running lint",
            "./gradlew assembleDebug" to "Building",
            "bun install" to "Installing",
            "ls -la" to "Running command",
        )
        words.forEach { (command, word) -> assertEquals(command, word, commandWord(command)) }
    }

    @Test
    fun theFolderItRunsInSaysNothing() {
        assertEquals("Running git", commandWord("cd ~/code/shop && git status"))
        assertEquals("a folder called build", "Running command", commandWord("cd /srv/shop/build; ls"))
        assertEquals("Running lint", commandWord("cd \"/srv/my build\" && bun run lint"))
    }

    @Test
    fun aFailedCommandIsNamedInFullOnlyWhenItIsShort() {
        assertEquals("bun run lint failed", failedCommandText("bun run lint"))
        assertEquals("Tests failed", failedCommandText("cd /srv/shop && time bun test"))
        assertEquals("Git failed", failedCommandText("git log --oneline --decorate --graph --all --since=yesterday"))
        assertEquals("Command failed", failedCommandText("python3 - <<'PY'\nprint(1)\nPY"))
    }
}
