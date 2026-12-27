package dev.usetroupe.android.feature.hosts

import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.sheet.SheetSwitchRow
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Settings › Computers and one computer's page against mockups `s-pcs` and `s-pc`. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class ComputersScreenTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val events = mutableListOf<Any>()

    private val studio = HostRowUi(
        id = "studio",
        name = "Studio",
        status = HostStatusWord.Online,
        isActive = true,
        routeDetail = "Relay",
        lastSeenDetail = "today, 20:14",
        pairedLabel = "3 Nov",
    )
    private val laptop = HostRowUi(
        id = "laptop",
        name = "Laptop",
        status = HostStatusWord.Offline,
        routeDetail = "Same Wi-Fi (last time)",
        lastSeenDetail = "today, 09:12",
        pairedLabel = "12 Dec",
    )
    private val state = HostPickerUiState(hosts = listOf(studio, laptop))

    private fun draw(dark: Boolean, fontScale: Float, content: @Composable () -> Unit) {
        composeRule.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, fontScale)) {
                TroupeTheme(dark = dark, reducedMotion = true, content = content)
            }
        }
        composeRule.waitForIdle()
    }

    private fun list(s: HostPickerUiState = state, dark: Boolean = true, fontScale: Float = 1f) = draw(dark, fontScale) {
        ComputersScreen(s, onBack = { events += "back" }, onAdd = { events += "add" }, thisPhone = {
            SectionLabel("This phone", top = 20.dp)
            SheetSwitchRow("Allow plain LAN connections", false, { events += "lan $it" }, subtitle = "Unencrypted http:// on your own network")
        }) { events += "open $it" }
    }

    private fun page(id: String, s: HostPickerUiState = state, dark: Boolean = true, fontScale: Float = 1f) = draw(dark, fontScale) {
        ComputerScreen(id, s, onBack = { events += "back" }, onCopyLog = { events += "log" }) { events += it }
    }

    private fun shot(name: String) = composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/$name.png")

    private fun tap(vararg texts: String) = texts.forEach { composeRule.onNodeWithText(it).performClick() }

    @Test
    fun everyComputerIsARowThatOpensItsOwnPage() {
        list()
        composeRule.onNodeWithText("In use, connected").assertIsDisplayed()
        composeRule.onNodeWithText("Last seen today, 09:12").assertIsDisplayed()
        shot("s-pcs_dark")
        tap("Laptop", "Allow plain LAN connections")
        composeRule.onNodeWithContentDescription("Add a computer").performClick()
        composeRule.onNodeWithContentDescription("Back").performClick()
        assertEquals(listOf<Any>("open laptop", "lan true", "add", "back"), events)
    }

    @Test
    fun light() {
        list(dark = false)
        shot("s-pcs_light")
    }

    @Test
    fun aLongNameAndLargeText() {
        val long = studio.copy(name = "Workstation in the studio upstairs", status = HostStatusWord.NeedsYou, needsPairing = true)
        list(HostPickerUiState(hosts = listOf(long, laptop), archived = listOf(laptop.copy(id = "old", name = "Old laptop"))), fontScale = 2f)
        composeRule.onNodeWithText("In use, needs pairing again").assertIsDisplayed()
        shot("s-pcs_text200_dark")
    }

    @Test
    fun theShownComputersPage() {
        page("studio")
        listOf("Relay", "3 Nov", "This phone forgets it. Your chats stay on Studio.").forEach { composeRule.onNodeWithText(it).assertIsDisplayed() }
        composeRule.onNodeWithText("Use this computer").assertDoesNotExist()
        shot("s-pc_dark")
        tap("Name", "Copy connection log", "Remove this computer")
        assertEquals(listOf(HostPickerEvent.StartRename("studio"), "log", HostPickerEvent.RequestRemove("studio")), events)
    }

    @Test
    fun theShownComputersPageLight() {
        page("studio", dark = false)
        shot("s-pc_light")
    }

    @Test
    fun anotherComputerCanBeUsedFromItsPage() {
        page("laptop")
        tap("Use this computer")
        assertEquals(listOf<Any>(HostPickerEvent.SelectHost("laptop")), events)
        shot("s-pc_other_dark")
    }

    @Test
    fun anArchivedComputerComesBackFromItsPage() {
        page("laptop", HostPickerUiState(archived = listOf(laptop.copy(archived = true))))
        tap("Move back to your computers")
        assertEquals(listOf<Any>(HostPickerEvent.ToggleArchive("laptop")), events)
    }

    @Test
    fun renameIsASheet() {
        page("laptop", state.copy(renamingId = "laptop", renameValue = "Work laptop"))
        shot("s-pc_rename_dark")
        tap("Save")
        assertEquals(listOf<Any>(HostPickerEvent.SaveRename), events)
    }

    @Test
    fun removeAsksFirst() {
        page("laptop", state.copy(removeTarget = laptop))
        composeRule.onNodeWithText("Remove Laptop?").assertIsDisplayed()
        shot("s-pc_remove_dark")
        tap("Remove")
        assertEquals(listOf<Any>(HostPickerEvent.ConfirmRemove), events)
    }

    @Test
    fun aCopiedLogSaysSo() {
        page("studio", state.copy(logCopied = true))
        composeRule.onNodeWithText("Copied").assertIsDisplayed()
    }
}
