package dev.usetroupe.android.core.design

import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.junit4.ComposeContentTestRule
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.unit.Density
import kotlin.math.abs
import kotlin.math.roundToInt

/** Less than this nobody sees. */
private const val SEEN_DP = 2f

private data class Place(val left: Float, val top: Float, val width: Float?, val height: Float)

/**
 * What moved or changed its size while [change] ran, one line each: `Quick chats: 53 down`, in dp. Every
 * text, label and test tag on the screen counts. A text that became another one is another thing, so words
 * that grew are no fault, and whatever they pushed is. The width of a text is the room it got, which nobody
 * sees. What came or went is not compared, and it fails when that leaves nothing.
 *
 * @param except things that are meant to move: a list that is scrolled, the button under a finger
 * @param stays a name that is there before and after, so a sheet that did not open is no sheet that stood still
 */
fun ComposeTestRule.shiftsWhen(except: (String) -> Boolean = { false }, stays: String? = null, change: () -> Unit): List<String> {
    waitForIdle()
    val before = places()
    change()
    waitForIdle()
    val after = places()
    val both = before.keys.filter { it in after && !except(it) }
    if (both.isEmpty() || (stays != null && stays !in both)) throw AssertionError("Not on both pictures: ${stays ?: "anything"}. Before: ${before.keys}. After: ${after.keys}")
    return both.mapNotNull { name -> shift(before.getValue(name), after.getValue(name))?.let { "$name: $it" } }
}

/** [shiftsWhen] a screen that [draw]s goes from one state to the next. [open] is what the user does before. */
fun <T> ComposeContentTestRule.shiftsBetween(
    from: T,
    to: T,
    textScale: Float = 1f,
    except: (String) -> Boolean = { false },
    stays: String? = null,
    open: () -> Unit = {},
    draw: @Composable (T) -> Unit,
): List<String> {
    var shown by mutableStateOf(from)
    setContent {
        TroupeTheme(reducedMotion = true) {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, textScale)) { draw(shown) }
        }
    }
    waitForIdle()
    open()
    return shiftsWhen(except, stays) { shown = to }
}

/** Where every named thing is, in dp from the corner of the screen, also the part a list has scrolled away. */
private fun ComposeTestRule.places(): Map<String, Place> {
    val seen = mutableMapOf<String, Int>()
    val places = linkedMapOf<String, Place>()
    fun visit(node: SemanticsNode) {
        node.name()?.let { name ->
            val n = seen.merge(name, 1, Int::plus)!!
            val at = node.positionInRoot
            val width = node.size.width.takeIf { SemanticsProperties.Text !in node.config }
            places[if (n == 1) name else "$name ($n)"] = with(density) { Place(at.x.toDp().value, at.y.toDp().value, width?.toDp()?.value, node.size.height.toDp().value) }
        }
        node.children.forEach(::visit)
    }
    onAllNodes(isRoot(), useUnmergedTree = true).fetchSemanticsNodes().forEach(::visit)
    return places
}

private fun SemanticsNode.name(): String? {
    val said = config.getOrNull(SemanticsProperties.Text)?.joinToString(" ") { it.text }
        ?: config.getOrNull(SemanticsProperties.EditableText)?.text
        ?: config.getOrNull(SemanticsProperties.ContentDescription)?.joinToString(" ")
    return said?.takeIf { it.isNotBlank() } ?: config.getOrNull(SemanticsProperties.TestTag)
}

private fun shift(before: Place, after: Place): String? {
    fun part(from: Float, to: Float, more: String, less: String): String? =
        (to - from).takeIf { abs(it) >= SEEN_DP }?.let { "${abs(it).roundToInt()} ${if (it > 0) more else less}" }
    return listOfNotNull(
        part(before.top, after.top, "down", "up"),
        part(before.left, after.left, "right", "left"),
        before.width?.let { from -> after.width?.let { part(from, it, "wider", "narrower") } },
        part(before.height, after.height, "taller", "shorter"),
    ).takeIf { it.isNotEmpty() }?.joinToString(", ")
}
