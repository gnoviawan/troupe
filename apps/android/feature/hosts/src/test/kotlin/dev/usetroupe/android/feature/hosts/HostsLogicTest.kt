package dev.usetroupe.android.feature.hosts

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Pure JVM tests for the hosts rules: parsing, formatting and ordering. */
class HostsLogicTest {
    // --- add-host parsing ------------------------------------------------------

    @Test
    fun parsesAnHttpsAddress() {
        assertEquals(
            HostsLogic.AddHostInput.Address("https://box.example.com"),
            HostsLogic.parseAddHostInput(" https://box.example.com/ "),
        )
    }

    @Test
    fun parsesAPlainHttpAddressWithPort() {
        assertEquals(
            HostsLogic.AddHostInput.Address("http://192.168.1.5:8080"),
            HostsLogic.parseAddHostInput("http://192.168.1.5:8080/"),
        )
    }

    @Test
    fun refusesANonHttpScheme() {
        assertEquals(HostsLogic.AddHostInput.Invalid, HostsLogic.parseAddHostInput("troupe://box"))
        assertEquals(HostsLogic.AddHostInput.Invalid, HostsLogic.parseAddHostInput("studio"))
        assertEquals(HostsLogic.AddHostInput.Invalid, HostsLogic.parseAddHostInput(""))
        assertEquals(HostsLogic.AddHostInput.Invalid, HostsLogic.parseAddHostInput("https://"))
    }

    @Test
    fun parsesADirectPairingLink() {
        val code = "c".repeat(43)
        val parsed = HostsLogic.parseAddHostInput(
            "https://box.example.com/#pair=$code&host=host-1&key=fingerprint-abc",
        )
        assertTrue(parsed is HostsLogic.AddHostInput.PairingLink)
        parsed as HostsLogic.AddHostInput.PairingLink
        assertEquals("https://box.example.com/", parsed.url)
        assertEquals(code, parsed.pairingCode)
        assertEquals("host-1", parsed.hostId)
        assertEquals("fingerprint-abc", parsed.keyFingerprint)
        assertFalse(parsed.isRelay)
    }

    @Test
    fun parsesARelayPairingLinkAndPercentDecodes() {
        val parsed = HostsLogic.parseAddHostInput(
            "https://app.usetroupe.dev/pair#pair=a%2Bb%2Fc&host=host%2D2&key=fp&spki=spki%3D&relay=https%3A%2F%2Fconnect.usetroupe.dev",
        )
        assertTrue(parsed is HostsLogic.AddHostInput.PairingLink)
        parsed as HostsLogic.AddHostInput.PairingLink
        assertEquals("a+b/c", parsed.pairingCode)
        assertEquals("host-2", parsed.hostId)
        assertEquals("spki=", parsed.hostPublicSpki)
        assertEquals("https://connect.usetroupe.dev", parsed.relayUrl)
        assertTrue(parsed.isRelay)
    }

    @Test
    fun refusesAPairingLinkMissingItsKey() {
        val code = "c".repeat(43)
        assertEquals(
            HostsLogic.AddHostInput.Invalid,
            HostsLogic.parseAddHostInput("https://box.example.com/#pair=$code&host=host-1"),
        )
    }

    @Test
    fun pairingCodeNeedsAWholeSecret() {
        assertTrue(HostsLogic.pairingCodeValid("c".repeat(43)))
        assertFalse(HostsLogic.pairingCodeValid("123456"))
        assertFalse(HostsLogic.pairingCodeValid("c".repeat(43) + "!"))
        assertTrue(HostsLogic.pairingCodeValid("  " + "c".repeat(43) + "\n"))
    }

    // --- formatting ------------------------------------------------------------

    @Test
    fun approvalCodeGroupsThreeAndThree() {
        assertEquals("482 913", HostsLogic.formatApprovalCode("482913"))
        assertEquals("4829", HostsLogic.formatApprovalCode("4829"))
        assertEquals("48291x", HostsLogic.formatApprovalCode("48291x"))
    }

    @Test
    fun aComputersLineSaysWhichOneIsInUseAndWhy() {
        fun line(status: HostStatusWord, active: Boolean = false, seen: String? = null, detail: String? = null) =
            HostsLogic.computerLine(HostRowUi("id", "Studio", status, isActive = active, lastSeenDetail = seen, statusDetail = detail))
        assertEquals("In use, connected", line(HostStatusWord.Online, active = true))
        assertEquals("Online", line(HostStatusWord.Online))
        assertEquals("Last seen today, 09:12", line(HostStatusWord.Offline, seen = "today, 09:12"))
        assertEquals("Offline", line(HostStatusWord.Offline))
        assertEquals("In use, connecting, Relay refused (503)", line(HostStatusWord.Connecting, active = true, detail = "Relay refused (503)"))
    }

    @Test
    fun relativeAgeMatchesThePwaBuckets() {
        val now = 1_000_000_000_000L
        assertEquals("now", HostsLogic.relativeAge(now - 30_000, now))
        assertEquals("now", HostsLogic.relativeAge(now + 60_000, now))
        assertEquals("5m", HostsLogic.relativeAge(now - 5 * 60_000, now))
        assertEquals("2h", HostsLogic.relativeAge(now - 2 * 3_600_000, now))
        assertEquals("3d", HostsLogic.relativeAge(now - 3 * 86_400_000, now))
        assertEquals("2w", HostsLogic.relativeAge(now - 14 * 86_400_000, now))
        assertEquals("", HostsLogic.relativeAge(0, now))
    }

    @Test
    fun offlineRowNamesTheLastSeenTime() {
        val row = HostRowUi(id = "a", name = "a", status = HostStatusWord.Offline, lastSeenLabel = "2h")
        assertEquals("Offline · Last seen 2h", HostsLogic.statusLabel(row))
    }

    @Test
    fun routeFollowsTheStatusWord() {
        val row = HostRowUi(id = "a", name = "a", status = HostStatusWord.Online, routeLabel = "Troupe Connect")
        assertEquals("Online · Troupe Connect", HostsLogic.statusLine(row))
    }

    @Test
    fun savedHostWithoutASeenTimeReadsSaved() {
        val row = HostRowUi(id = "a", name = "a", status = HostStatusWord.NotSetUp)
        assertEquals(HostsCopy.HOST_SAVED, HostsLogic.statusLabel(row))
    }

    @Test
    fun changesStatusLinesMatchThePwa() {
        assertEquals(
            "View only on webapp-16bf",
            HostsLogic.changesStatusLine(ChangesRequestStatus.Available, null, "webapp-16bf"),
        )
        assertEquals(
            "webapp-16bf lets devices view only. Change it on webapp-16bf in Settings > Remote access.",
            HostsLogic.changesStatusLine(ChangesRequestStatus.Refused, ChangesRefusal.HostViewOnly, "webapp-16bf"),
        )
        assertEquals(
            HostsCopy.CHANGES_FAILED,
            HostsLogic.changesStatusLine(ChangesRequestStatus.Refused, null, null),
        )
    }

    @Test
    fun stepLineIsOneBased() {
        assertEquals("Step 1 of 3", HostsLogic.stepLine(FirstRunStep.Welcome))
        assertEquals("Step 3 of 3", HostsLogic.stepLine(FirstRunStep.Project))
    }

    @Test
    fun agentStatusWords() {
        assertEquals("Ready", HostsLogic.agentStatusWord(AgentStatus.Ready))
        assertEquals("Needs Node.js", HostsLogic.agentStatusWord(AgentStatus.NeedsNode))
        assertEquals("Not available here", HostsLogic.agentStatusWord(AgentStatus.NotAvailable))
    }

    // --- ordering --------------------------------------------------------------

    @Test
    fun ordersThisComputerThenReachableThenUnreachableAlphabetically() {
        val rows = listOf(
            HostRowUi(id = "4", name = "zeta", status = HostStatusWord.Offline),
            HostRowUi(id = "3", name = "beta", status = HostStatusWord.Online),
            HostRowUi(id = "2", name = "alpha", status = HostStatusWord.Offline),
            HostRowUi(id = "1", name = "mine", status = HostStatusWord.Offline, tag = HostTag.ThisComputer),
            HostRowUi(id = "5", name = "gamma", status = HostStatusWord.Connecting),
        )
        assertEquals(
            listOf("1", "3", "5", "2", "4"),
            HostsLogic.orderHosts(rows).map { it.id },
        )
    }

    @Test
    fun copyFillLeavesUnknownPlaceholders() {
        assertEquals(
            "Online · Troupe Connect",
            HostsLogic.statusLine(
                HostRowUi(id = "a", name = "a", status = HostStatusWord.Online, routeLabel = "Troupe Connect"),
            ),
        )
        assertEquals("Open {name}", HostsCopy.fill(HostsCopy.GATE_DIRECT_TITLE))
        assertEquals("Open box", HostsCopy.fill(HostsCopy.GATE_DIRECT_TITLE, mapOf("name" to "box")))
    }

    @Test
    fun a_bare_host_gets_https() {
        assertEquals(HostsLogic.AddHostInput.Address("https://box.example.com"), HostsLogic.parseAddHostInput("box.example.com"))
        assertEquals(HostsLogic.AddHostInput.Address("https://studio.local:8188"), HostsLogic.parseAddHostInput("studio.local:8188"))
        assertEquals(HostsLogic.AddHostInput.Address("https://10.0.2.2:8188"), HostsLogic.parseAddHostInput("10.0.2.2:8188"))
        assertEquals(HostsLogic.AddHostInput.Invalid, HostsLogic.parseAddHostInput("a".repeat(43)))
    }
}
