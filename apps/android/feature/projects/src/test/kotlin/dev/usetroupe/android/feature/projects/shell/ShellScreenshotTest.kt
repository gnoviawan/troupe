package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Screenshots of every shell screen and state at the PWA's phone viewport: 412x915 dp, dark by
 * default and light where the brief asks for it. Reduced motion is on so captures are stable.
 * Files are named after the PWA evidence they mirror (`02-drawer-open.png`, `03-project-host-switcher.png`,
 * `04-drawer-chat-list.png`).
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class ShellScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun capture(name: String, state: ShellUiState, dark: Boolean = true) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                MobileShellScreen(
                    state = state,
                    onEvent = {},
                    content = { ShellPane() },
                )
            }
        }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/$name.png")
    }

    /** `02-drawer-open.png`: the drawer over the shell, four Active chats and the Quick chats heading. */
    @Test
    fun drawerOpenDark() = capture("02_drawer_open_dark", ShellSamples.drawerOpen())

    @Test
    fun drawerOpenLight() = capture("02_drawer_open_light", ShellSamples.drawerOpen(), dark = false)

    /** `04-drawer-chat-list.png`: every list group, a Quick chat row and Load more. */
    @Test
    fun drawerChatListDark() = capture("04_drawer_chat_list_dark", ShellSamples.drawerChatList())

    @Test
    fun drawerEmptyDark() = capture("drawer_empty_dark", ShellSamples.emptyDrawer())

    @Test
    fun drawerSearchNoMatchDark() = capture("drawer_search_no_match_dark", ShellSamples.drawerSearchNoMatch())

    /** `03-project-host-switcher.png`: the host picker in front of the drawer. */
    @Test
    fun hostSwitcherDark() = capture("03_project_host_switcher_dark", ShellSamples.hostSwitcher())

    @Test
    fun hostSwitcherLight() = capture("03_project_host_switcher_light", ShellSamples.hostSwitcher(), dark = false)

    @Test
    fun projectSwitcherDark() = capture("03_project_switcher_dark", ShellSamples.projectSwitcher())

    @Test
    fun headerDark() = capture("header_dark", ShellSamples.header())

    @Test
    fun headerAttentionDark() = capture(
        "header_attention_dark",
        ShellSamples.header().copy(title = "Why does token refresh fail", attentionCount = 3),
    )

    @Test
    fun moreSheetDark() = capture("sheet_header_more_dark", ShellSamples.moreSheet())

    @Test
    fun chatActionsDark() = capture("sheet_chat_actions_dark", ShellSamples.chatActions())

    @Test
    fun chatActionsRenameDark() = capture("sheet_chat_actions_rename_dark", ShellSamples.renameChat())

    @Test
    fun deleteConfirmDark() = capture("confirm_delete_chat_dark", ShellSamples.deleteConfirm())
}

/** The workspace pane behind the shell: the launcher's hero line, as the PWA draws it. */
@Composable
private fun ShellPane() {
    val colors = TroupeTheme.colors
    Box(Modifier.fillMaxSize().background(colors.background), contentAlignment = Alignment.Center) {
        Column(
            Modifier.fillMaxWidth().padding(horizontal = 24.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text(
                text = "What should we do in webapp-16bf?",
                style = TroupeTheme.typography.hero,
                color = colors.mutedForeground,
                textAlign = TextAlign.Center,
            )
        }
    }
}
