package dev.usetroupe.android.core.design

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class AgentLogoCatalogTest {
    private val mono = """<svg viewBox="0 0 24 24"><path fill="currentColor" d="M0 0h24v24H0z"/></svg>"""
    private val colour = """<svg viewBox="0 0 24 24"><path fill="#4796E3" d="M0 0h24v24H0z"/></svg>"""
    private val seedBrand = AgentBrand(light = "#C15F3C", dark = "#D97757")
    private val hostBrand = AgentBrand(light = "#111111", dark = "#222222")

    private val catalog = AgentLogoCatalog(
        bundled = mapOf("claude-acp" to mono, "gemini" to colour),
        seed = mapOf("claude-acp" to AgentLogoOverride(brand = seedBrand)),
    )

    @Test
    fun aBundledSingleColourLogoTakesTheSeedBrand() {
        assertEquals(mono to seedBrand, catalog.resolve(AgentLogoSpec("claude-acp")))
    }

    @Test
    fun aFullColourLogoKeepsItsOwnFills() {
        val gemini = AgentLogoSpec("gemini", host = AgentLogoOverride(brand = hostBrand))
        assertEquals(colour to null, catalog.resolve(gemini))
    }

    @Test
    fun theHostOverlayReplacesTheSeedForItsAgent() {
        val hostIcon = mono.replace("M0 0", "M1 1")
        val spec = AgentLogoSpec("claude-acp", host = AgentLogoOverride(icon = hostIcon, brand = hostBrand))
        assertEquals(hostIcon to hostBrand, catalog.resolve(spec))
    }

    @Test
    fun aStoredIconWinsAndAnUploadedOneIsNeverBranded() {
        val uploaded = mono.replace("M0 0", "M2 2")
        assertEquals(uploaded to null, catalog.resolve(AgentLogoSpec("claude-acp", customSvg = uploaded)))
        assertEquals(mono to seedBrand, catalog.resolve(AgentLogoSpec("claude-acp", customSvg = mono)))
    }

    @Test
    fun anIconWithAForbiddenElementIsRefused() {
        val script = """<svg><script>alert(1)</script></svg>"""
        // The host's entry replaces the seed's for that agent, so its missing brand stays missing.
        assertEquals(mono to null, catalog.resolve(AgentLogoSpec("claude-acp", host = AgentLogoOverride(icon = script))))
        assertNull(catalog.resolve(AgentLogoSpec("custom", customSvg = script)))
    }

    @Test
    fun anAgentWithNoLogoAnywhereDrawsThePlaceholder() {
        assertNull(catalog.resolve(AgentLogoSpec("unknown-agent")))
        assertNull(catalog.resolve(AgentLogoSpec(null)))
    }

    @Test
    fun aBrandNeedsHexColoursAndAGradientNeedsBothStopPairs() {
        assertNull(parseAgentBrand("red", "#000000"))
        assertEquals(AgentBrand("#000000", "#FFFFFF"), parseAgentBrand("#000000", "#FFFFFF", listOf("#000000", "#111111")))
        assertEquals(
            AgentBrand("#000000", "#FFFFFF", "#000000" to "#111111", "#222222" to "#333333"),
            parseAgentBrand("#000000", "#FFFFFF", listOf("#000000", "#111111"), listOf("#222222", "#333333")),
        )
    }
}
