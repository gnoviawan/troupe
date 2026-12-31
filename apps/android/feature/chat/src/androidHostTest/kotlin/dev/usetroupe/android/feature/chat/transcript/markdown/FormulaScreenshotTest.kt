package dev.usetroupe.android.feature.chat.transcript.markdown

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The formulas of a card's text: on the line, on their own, wide, and one that cannot be drawn. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w360dp-h800dp-xxhdpi")
class FormulaScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    /** The text of a loan card, then the shapes that move a baseline or run out of room. */
    private val text = """
        |The monthly payment is
        |
        |$$ M = P \frac{r(1+r)^n}{(1+r)^n - 1} $$
        |
        |where **P** is the loan, ${'$'}r${'$'} the monthly rate and ${'$'}n${'$'} the number of months. Over all months:
        |
        |$$ \sum_{k=1}^{n} \frac{M}{(1+r)^k} = P $$
        |
        |On the line: ${'$'}x_1^2${'$'}, ${'$'}\frac{a}{b}${'$'}, ${'$'}\sqrt{x+1}${'$'} and \(\int_0^1 f(x)\,dx\) keep the baseline of the words beside them.
        |
        |$$ (a+b)^6 = a^6 + 6a^5b + 15a^4b^2 + 20a^3b^3 + 15a^2b^4 + 6ab^5 + b^6 + \alpha + \beta + \gamma $$
        |
        |This one is not TeX: ${'$'}\nosuch{x}${'$'}, and this is money: ${'$'}5 to ${'$'}10.
    """.trimMargin()

    @Composable
    private fun Page(dark: Boolean, fontScale: Float) {
        TroupeTheme(dark = dark, reducedMotion = true) {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, fontScale)) {
                Column(Modifier.width(360.dp).background(TroupeTheme.colors.terminalBg).padding(16.dp)) {
                    val blocks = parseMarkdown(text, options = MarkdownOptions(filePathLinks = false, math = true))
                    MarkdownBlocks(blocks, caret = false, animate = false, modifier = Modifier.fillMaxWidth())
                }
            }
        }
    }

    private fun shoot(name: String, dark: Boolean, fontScale: Float = 1f) {
        composeRule.setContent { Box(Modifier.testTag("page")) { Page(dark, fontScale) } }
        composeRule.waitForIdle()
        // The formula fonts load once, off the main thread.
        Thread.sleep(3_000)
        composeRule.waitForIdle()
        composeRule.onNodeWithTag("page").captureRoboImage("build/outputs/roborazzi/cards/$name.png")
    }

    @Test
    fun formulasDark() = shoot("formulas-dark", dark = true)

    @Test
    fun formulasLight() = shoot("formulas-light", dark = false)

    @Test
    @Config(sdk = [34], qualifiers = "w360dp-h1600dp-xxhdpi")
    fun formulasLargeText() = shoot("formulas-dark-font2", dark = true, fontScale = 2f)
}
