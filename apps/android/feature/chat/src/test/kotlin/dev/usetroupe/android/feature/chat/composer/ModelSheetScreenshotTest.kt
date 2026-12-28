package dev.usetroupe.android.feature.chat.composer

import android.view.View
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeUp
import androidx.compose.ui.unit.Density
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The model sheet in every state of the mockup (`m-*`), and where there is little room, dark and light. */
@RunWith(ParameterizedRobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xhdpi")
class ModelSheetScreenshotTest(private val dark: Boolean) {
    @get:Rule
    val composeRule = createComposeRule()

    private lateinit var view: View
    private var state by mutableStateOf(LauncherUiState(projectName = null, picker = ModelSheetFakes.devin))

    private fun shoot(name: String, picker: ModelPickerState, text: Float = 1f, context: ContextMeter? = null, before: () -> Unit = {}) {
        state = PickerFakes.newChat.copy(picker = picker, draft = ComposerDraft("Add a rate limit to the upload route"))
        composeRule.setContent {
            view = LocalView.current
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, text)) {
                TroupeTheme(dark = dark, reducedMotion = true) {
                    Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) {
                        if (context == null) {
                            HomePage(state, onEvent = { state = state.reduce(it) })
                        } else {
                            ComposerScreen(ComposerUiState(picker = state.picker, context = context), onEvent = {}, opening = rememberComposerOpening(open = true))
                        }
                    }
                }
            }
        }
        composeRule.waitForIdle()
        before()
        composeRule.waitForIdle()
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/model/$name-${if (dark) "dark" else "light"}.png")
    }

    private fun tap(tag: String) = composeRule.onNodeWithTag(tag, useUnmergedTree = true).performClick()

    private fun find(words: String) {
        tap("picker-find")
        composeRule.waitForIdle()
        composeRule.runOnIdle { state = state.reduce(LauncherEvent.Picker(ModelPickerEvent.QueryChanged(words))) }
    }

    private fun keyboard(dp: Int) = composeRule.runOnIdle {
        ViewCompat.dispatchApplyWindowInsets(view, WindowInsetsCompat.Builder().setInsets(WindowInsetsCompat.Type.ime(), Insets.of(0, 0, 0, dp * 2)).setVisible(WindowInsetsCompat.Type.ime(), true).build())
    }

    @Test fun devin() = shoot("m-devin", ModelSheetFakes.devin)

    @Test fun asking() = shoot("m-asking", ModelSheetFakes.devin) { composeRule.runOnIdle { state = state.copy(picker = ModelSheetFakes.asking) } }

    @Test fun threeLevels() = shoot("m-devin-3-levels", ModelSheetFakes.devinThreeLevels)

    @Test fun end() = shoot("m-devin-end", ModelSheetFakes.devinThreeLevels) {
        composeRule.onNodeWithTag("picker-models").performScrollToNode(hasTestTag("picker-model-DeepSeek V4 Pro")).performTouchInput { swipeUp() }
    }

    @Test fun claude() = shoot("m-claude", ModelSheetFakes.claude)

    @Test fun codex() = shoot("m-codex", ModelSheetFakes.codex)

    @Test fun cursor() = shoot("m-cursor", ModelSheetFakes.cursor)

    @Test fun openCodeNone() = shoot("m-opencode-none", ModelSheetFakes.openCode)

    @Test fun openCodeSevenLevels() = shoot("m-opencode-7", ModelSheetFakes.openCodeSevenLevels)

    @Test fun recent() = shoot("m-recent", ModelSheetFakes.openCodeSevenLevels) { tap("picker-recent") }

    @Test fun recentWithTheOneThatIsSet() = shoot("x-recent-set", ModelSheetFakes.devin) { tap("picker-recent") }

    @Test fun found() = shoot("m-find", ModelSheetFakes.devin) { find("gpt 6") }

    @Test fun closed() = shoot("m-closed", ModelSheetFakes.devin.copy(sheetOpen = false))

    @Test fun moreSettings() = shoot("x-more-settings", ModelSheetFakes.moreSettings)

    @Test fun moreSettingsPage() = shoot("x-more-settings-page", ModelSheetFakes.moreSettings.copy(path = listOf(MoreSettings)))

    @Test fun moreAgents() = shoot("x-more-agents", ModelSheetFakes.claude.copy(path = listOf(ModelSheetRoute.MoreAgents)))

    @Test fun loading() = shoot("x-loading", ModelSheetFakes.loading)

    @Test fun failed() = shoot("x-failed", ModelSheetFakes.failed)

    @Test fun settingsFailed() = shoot("x-settings-failed", ModelSheetFakes.settingsFailed)

    @Test fun notSetUp() = shoot("x-not-set-up", ModelSheetFakes.notSetUp)

    @Test fun armed() = shoot("x-armed", ModelSheetFakes.armed, context = PickerFakes.context)

    @Test fun context() = shoot("x-context", ModelSheetFakes.claude, context = PickerFakes.context)

    @Test fun bigText() = shoot("x-text-200", ModelSheetFakes.claude, text = 2f)

    @Test
    @Config(qualifiers = "w360dp-h740dp-xhdpi")
    fun narrow() = shoot("x-360", ModelSheetFakes.claude)

    @Test
    @Config(qualifiers = "w360dp-h740dp-xhdpi")
    fun narrowBigText() = shoot("x-360-text-200", ModelSheetFakes.moreSettings, text = 2f)

    @Test
    @Config(qualifiers = "w360dp-h640dp-xhdpi")
    fun shortWithKeyboard() = shoot("x-short-keyboard", ModelSheetFakes.devin) {
        find("gpt 6")
        keyboard(300)
    }

    companion object {
        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "dark={0}")
        fun looks(): List<Array<Any>> = listOf(arrayOf(true), arrayOf(false))
    }
}
