package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.material3.Text
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-mdpi")
class OneLineTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val full = "Edited 3 files, created 2 files, ran 14 commands"
    private val summed = "Edited 5 files, ran 14 commands"
    private val changes = "Edited 5 files"

    private fun shownAt(width: Int): List<String> {
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                Box(Modifier.requiredWidth(width.dp)) { OneLine(full, listOf(summed, changes)) { Text(it, style = TroupeTheme.typography.row, maxLines = 1) } }
            }
        }
        return listOf(full, summed, changes).filter { composeRule.onNodeWithText(it, useUnmergedTree = true).fetchSemanticsNode().layoutInfo.isPlaced }
    }

    @Test
    fun allTheWordsShowWhereTheyFit() = assertEquals(listOf(full), shownAt(400))

    @Test
    fun oneSumShowsWhereTheyDoNot() = assertEquals(listOf(summed), shownAt(270))

    @Test
    fun theSumAloneShowsWhereThatDoesNotFitEither() = assertEquals(listOf(changes), shownAt(150))
}
