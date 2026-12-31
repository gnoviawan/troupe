package dev.usetroupe.android.core.design

import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.Composable
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.assertIsNotFocused
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import dev.usetroupe.android.core.design.sheet.SheetSearchField
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The keyboard's Search key puts the keyboard away, so the results under it can be read. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class SearchKeyTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun searchKeyLeavesTheField(field: @Composable () -> Unit) {
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                Column {
                    TroupeButton("Before", {})
                    field()
                }
            }
        }
        val search = composeRule.onNodeWithContentDescription("Search files")
        search.performClick()
        search.assertIsFocused()
        search.performImeAction()
        search.assertIsNotFocused()
    }

    @Test
    fun ofASearchPage() = searchKeyLeavesTheField { SearchHeader("read", {}, {}, placeholder = "Search", label = "Search files") }

    @Test
    fun ofAPage() = searchKeyLeavesTheField { SearchField("read", {}, placeholder = "Search", label = "Search files") }

    @Test
    fun ofASheet() = searchKeyLeavesTheField { SheetSearchField("read", {}, placeholder = "Search", label = "Search files") }
}
