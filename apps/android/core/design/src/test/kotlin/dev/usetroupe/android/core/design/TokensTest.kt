package dev.usetroupe.android.core.design

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Token values against the UI spec (section 1.2), which took them from the running theme. */
class TokensTest {
    private val dark = TroupeColors.Dark
    private val light = TroupeColors.Light

    @Test
    fun darkSurfacesMatchTheSpec() {
        assertEquals(Color(0xFF08090A), dark.background)
        assertEquals(Color(0xFF0F1011), dark.card)
        assertEquals(Color(0xFF161718), dark.popover)
        assertEquals(Color(0xFFE5E5E6), dark.foreground)
        assertEquals(Color(0xFF1D1E1F), dark.muted)
        assertEquals(Color(0xFF8A8F98), dark.mutedForeground)
        assertEquals(Color(0xFF242526), dark.border)
        assertEquals(Color(0xFF0D74CE), dark.primaryFill)
        assertEquals(Color(0xFF3B9EFF), dark.primary)
        assertTrue(dark.isDark)
    }

    @Test
    fun lightSurfacesMatchTheSpec() {
        assertEquals(Color(0xFFFFFFFF), light.background)
        assertEquals(Color(0xFF171717), light.foreground)
        assertEquals(Color(0xFFF3F3F3), light.muted)
        assertEquals(Color(0xFF6B6B6B), light.mutedForeground)
        assertEquals(Color(0xFF026EC6), light.primary)
        assertFalse(light.isDark)
    }

    @Test
    fun derivedTokensResolve() {
        // color-mix(in oklab, popover, foreground 19.5%), index.css:473.
        assertEquals(Color(0xFF38393A), dark.popoverEdge)
        assertEquals(Color(0xFFCCCCCC), light.popoverEdge)
        // `#ffffff12` keeps its alpha.
        assertEquals(Color(0x12FFFFFF), dark.switchTrackOff)
        assertEquals(dark.muted, dark.keycapFill)
        assertEquals(Color(0xFFFFFFFF), light.keycapFill)
    }

    @Test
    fun everyAppearanceHasTheSameTokens() {
        assertEquals(dark.tokens().map { it.first }, light.tokens().map { it.first })
        assertTrue(dark.tokens().size >= 100)
    }

    @Test
    fun shadowStringsParseLikeCss() {
        val emboss = TroupeShadows.Dark.emboss.layers
        assertEquals(5, emboss.size)
        assertEquals(ShadowLayer(0.dp, 0.dp, 0.dp, 0.5.dp, Color(0xFF000000)), emboss[0])
        assertEquals(ShadowLayer(0.dp, 1.dp, 3.dp, 0.dp, Color(0xB3000000)), emboss[1])
        assertEquals(ShadowLayer(0.dp, -2.dp, 0.dp, 0.dp, Color(0x59000000), inset = true), emboss[4])

        val sm = TroupeShadow.parse("0 1px 3px 0 rgb(0 0 0 / 0.1), 0 1px 2px -1px rgb(0 0 0 / 0.1)").layers
        assertEquals(-1f, sm[1].spread.value, 0f)
        assertEquals(0.1f, sm[1].color.alpha, 0.01f)

        val pill = TroupeShadow.parse("0 4px 16px oklch(0 0 0 / 0.4)").layers.single()
        assertEquals(Color.Black.copy(alpha = 0.4f), pill.color)

        // `0 0 #0000` (no shadow) drops out.
        assertTrue(TroupeShadow.parse("0 0 #0000").layers.isEmpty())
        assertTrue(TroupeShadow.parse("none").layers.isEmpty())
    }

    @Test
    fun controlShadowUsesThePopoverEdge() {
        val ring = TroupeShadows.Dark.control.layers.first()
        assertEquals(0.5f, ring.spread.value, 0f)
        assertEquals(TroupeColors.Dark.popoverEdge, ring.color)
    }
}
