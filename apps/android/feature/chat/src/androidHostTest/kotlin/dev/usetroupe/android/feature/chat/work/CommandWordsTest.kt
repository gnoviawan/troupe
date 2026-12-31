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
        assertEquals("Running command", commandWord("cd /srv/my\\ build && ls"))
        assertEquals("Running command", commandWord("cd /srv/shop/build\nls"))
    }

    @Test
    fun aFailedCommandIsNamedInFullOnlyWhenItIsShort() {
        assertEquals("bun run lint failed", failedCommandText("bun run lint"))
        assertEquals("Tests failed", failedCommandText("cd /srv/shop && time bun test"))
        assertEquals("Git failed", failedCommandText("git log --oneline --decorate --graph --all --since=yesterday"))
        assertEquals("Command failed", failedCommandText("python3 - <<'PY'\nprint(1)\nPY"))
    }

    @Test
    fun aWordInAPathOrASearchIsNotWhatFailed() {
        val others = listOf(
            "grep -rn uploadLimit apps/android/app/src/test | head -20",
            "ps aux | grep test",
            "cat docs/build.md | grep missing",
            "curl -s https://add.example.com/x | jq .",
            "bun run build && bun test src/upload/limits",
            "test -f apps/web/dist/index.html && echo present",
            "docker run --rm -v data:/data my-test-image sh | tail",
            "python3 -c \"raise Exception('test fixture missing in the folder')\"",
            "./gradlew testDebugUnitTest lintDebug --continue 2>&1 | tail -20",
        )
        others.forEach { assertEquals(it, "Command failed", failedCommandText(it)) }
        assertEquals("Tests failed", failedCommandText("CI=1 timeout 600 ./gradlew :feature:chat:testDebugUnitTest --continue | tail -20"))
        assertEquals("Build failed", failedCommandText("./gradlew :app:assembleDebugAndroidTest --stacktrace | tail"))
        assertEquals("Installing", commandWord("test -d node_modules || bun install"))
        assertEquals("Build failed", failedCommandText("cd apps/web && time npx tsc --noEmit"))
    }
}
