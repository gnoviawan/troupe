package dev.usetroupe.android.core.data.connectors

import dev.usetroupe.android.core.data.domain.InstallEnded
import dev.usetroupe.android.core.model.InstallMount
import dev.usetroupe.android.core.model.InstallNamespace
import dev.usetroupe.android.core.model.InstallNextStep
import dev.usetroupe.android.core.model.InstallProvenanceView
import dev.usetroupe.android.core.model.InstallReview
import dev.usetroupe.android.core.model.InstallReviewValue
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class InstallWordsTest {
    /** As the host makes it (`mcp_catalog/plan_tests.rs`): the arguments start with the command itself. */
    private val program = InstallReview(
        transport = "stdio",
        command = "docker",
        argv = listOf("docker", "run", "-v", "/:/host", "", "ghcr.io/a/b:1.0"),
        env = listOf(InstallReviewValue("ROOT", "/files"), InstallReviewValue("MODE", ""), InstallReviewValue("TOKEN", isSecret = true)),
        hostMounts = listOf(InstallMount("/srv/data"), InstallMount("/home/a\n/b", sensitive = true)),
        warnings = listOf("runs-local-code", "mounts-sensitive-path", "from-the-future"),
        provenance = InstallProvenanceView(InstallNamespace("github", account = "example"), "https://github.com/example/files", "1.4.0"),
    )

    @Test
    fun aProgramShowsEveryArgumentFolderAndSettingToTheLetter() {
        assertEquals(
            listOf(
                InstallFact("Runs on Studio", "docker\nrun\n-v\n/:/host\n(empty)\nghcr.io/a/b:1.0", code = true),
                InstallFact("Who can use it", "Every agent on Studio, from the next chat on"),
                InstallFact("Folders it can change", "/srv/data\n/home/a\\n/b", code = true),
                InstallFact("Settings it gets", "ROOT: /files\nMODE: (empty)\nTOKEN: secret, not shown", code = true),
                InstallFact("Published by", "GitHub account example, version 1.4.0"),
                InstallFact("Source code", "https://github.com/example/files", code = true),
            ),
            program.facts("Studio"),
        )
        assertEquals("docker run -v /:/host  ghcr.io/a/b:1.0", program.target())
    }

    @Test
    fun theWorstWarningIsFirstAndAnUnknownOneIsStillShown() {
        val warnings = program.warningWords("Studio")
        assertTrue(warnings.first().danger)
        assertEquals("This runs a program on Studio with your permissions.", warnings[1].text)
        assertEquals("The computer warns about this one: from-the-future", warnings[2].text)
    }

    @Test
    fun anAddressShowsWhereItConnects() {
        val review = InstallReview(transport = "http", url = "https://mcp.linear.app/mcp", warnings = listOf("sends-data-remote"))
        assertEquals("https://mcp.linear.app/mcp", review.target())
        assertEquals(InstallFact("Connects to", "https://mcp.linear.app/mcp", code = true), review.facts("Studio").first())
        assertEquals("This sends data from your chats to another server.", review.warningWords("Studio").single().text)
    }

    @Test
    fun theTextAroundASecretIsShown() {
        val review = InstallReview(
            transport = "http",
            url = "https://tre-app.com/api/us/mcp",
            headers = listOf(
                InstallReviewValue("Authorization", "Bearer {token}", isSecret = true),
                InstallReviewValue("X-Key", isSecret = true),
                InstallReviewValue("X-Client", "termul"),
            ),
        )
        assertEquals(
            InstallFact("Sent with every request", "Authorization: Bearer {token}\nX-Key: secret, not shown\nX-Client: termul", code = true),
            review.facts("Studio").last(),
        )
    }

    private fun ended(outcome: String, name: String? = "Linear", steps: List<InstallNextStep> = emptyList()) =
        InstallEnded("mcp-1", outcome, name, "id-1", steps, signInNeeded = false).words()

    @Test
    fun everyEndHasWords() {
        val steps = listOf(
            InstallNextStep("oauth", message = "Sign in to this server. Use the Sign in button on the card."),
            InstallNextStep("runtime", runtime = "uvx", message = "Install uvx so `uvx` is available, then try the server again."),
        )
        assertEquals(
            InstallOutcome(
                "mcp-1",
                "Linear is added",
                listOf("Sign in to it: open Settings, then Connectors.", "Install uvx so `uvx` is available, then try the server again."),
            ),
            ended("installed", steps = steps),
        )
        assertEquals("Linear is already there", ended("already_exists").title)
        assertEquals("Linear: the request ended", ended("unseen").title)
        assertEquals(InstallOutcome("mcp-1", "The connector was not added", listOf("Nothing was saved.")), ended("error", name = null))
    }
}
