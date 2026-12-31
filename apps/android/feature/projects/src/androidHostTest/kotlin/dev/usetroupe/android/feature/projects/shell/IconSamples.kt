package dev.usetroupe.android.feature.projects.shell

import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.test.junit4.ComposeTestRule
import dev.usetroupe.android.core.design.ProjectLook
import dev.usetroupe.android.core.design.ProjectLooks

/** The icons of made-up projects: a whole tile, a black mark on nothing, none and a picked colour, and a wide one. */
object IconSamples : ProjectLooks {
    val ORANGE = Color(0xFFFF6600)

    private val icons = mapOf(
        "troupe-web" to svg("0 0 32 32", "<rect width='32' height='32' fill='#ff6600'/><circle cx='16' cy='16' r='7' fill='#fff'/>"),
        "api-server" to svg("0 0 32 32", "<path d='M16 4L28 27H4z' fill='#000'/>"),
        "docs-site" to svg("0 0 96 32", "<rect y='4' width='24' height='24' rx='4' fill='#0091ff'/><rect x='32' y='10' width='64' height='12' rx='3' fill='#0091ff'/>"),
    )

    private fun svg(box: String, body: String) = "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' viewBox='$box'>$body</svg>"

    @Composable
    override fun of(projectId: String) = ProjectLook(icons[projectId], color = "purple".takeIf { projectId == "billing-api" })

    /** They are drawn off the main thread. */
    fun drawn(rule: ComposeTestRule) = repeat(3) {
        rule.waitForIdle()
        Thread.sleep(100)
    }
}
