package dev.usetroupe.android.core.data.connectors

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.model.CatalogItem
import dev.usetroupe.android.core.model.CatalogReason
import dev.usetroupe.android.core.model.ConnectorLaunch
import dev.usetroupe.android.core.model.ConnectorValue
import dev.usetroupe.android.core.model.InstallChoice
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertNull
import kotlin.test.assertTrue

class LinkConnectorTest : PlatformTest() {
    private fun address(typed: String) = (webAddress(typed) as? Typed.Ok)?.value

    @Test
    fun `an address may leave out https and nothing else`() {
        assertEquals("https://mcp.linear.app/mcp", address(" mcp.linear.app/mcp "))
        assertEquals("http://localhost:3000/mcp", address("http://localhost:3000/mcp#top"))
        assertEquals(null, address(""))
        assertEquals(null, address("not an address"))
        assertEquals(null, address("ftp://files.example"))
        assertEquals("Take the name and password out of the address. A key has its own field.", (webAddress("https://me:pw@x.example") as Typed.Wrong).words)
    }

    @Test
    fun `a bare token is sent as a bearer token and nothing prints it`() {
        assertEquals("Bearer lin_1", (authorization(" lin_1\n") as Typed.Ok).value)
        assertEquals("Basic abc", (authorization("Basic abc") as Typed.Ok).value)
        assertNull((authorization("  ") as Typed.Ok).value)
        assertIs<Typed.Wrong>(authorization("a\nb"))
        assertFalse("lin_1" in authorization("lin_1").toString())
    }

    @Test
    fun `a name of a variable is told from a key with a dollar in it`() {
        listOf("\$LINEAR_KEY", " \${LINEAR_KEY} ", "Bearer \$KEY").forEach { assertTrue(looksLikeVariable(it), it) }
        listOf("pa\$\$word", "a\$b", "sk-1", "\$", "\$5.00 off", "").forEach { assertFalse(looksLikeVariable(it), it) }
    }

    @Test
    fun `a link is reviewed without its key`() {
        val link = linkTo("https://mcp.linear.app/sse", "Bearer lin_1")
        assertTrue(link.sse)
        assertFalse(linkTo("https://mcp.linear.app/mcp", null).sse)
        val facts = link.review().facts("Studio", "Its tools show here later.")
        assertEquals(
            listOf(
                InstallFact("Connects to", "https://mcp.linear.app/sse", code = true),
                InstallFact("Who can use it", "Every agent on Studio, from the next chat on"),
                InstallFact("What it can do", "Its tools show here later."),
                InstallFact("Sent with every request", "Authorization: secret, not shown", code = true),
            ),
            facts,
        )
        assertEquals(listOf("This sends data from your chats to another server."), link.review().warningWords("Studio").map { it.text })
        assertEquals(2, linkTo("http://far.example", null).review().warnings.size)
        assertEquals(1, linkTo("http://localhost:3000", null).review().warnings.size)
    }

    @Test
    fun `an edit keeps what nobody touched`() {
        val saved = ConnectorLaunch.Remote("https://a.example/x", listOf(ConnectorValue("X-Client", "troupe"), ConnectorValue("authorization", "Bearer old")), sse = true)
        assertTrue(saved.hasKey)
        assertEquals(listOf("X-Client"), saved.otherHeaders)
        assertEquals(saved, saved.changed("https://a.example/x", KeyEdit.Keep))
        assertEquals(listOf(ConnectorValue("X-Client", "troupe")), saved.changed("https://a.example/x", KeyEdit.Remove).headers)
        val moved = saved.changed("https://b.example/mcp", KeyEdit.Replace("Bearer new"))
        assertEquals(ConnectorLaunch.Remote("https://b.example/mcp", listOf(ConnectorValue("X-Client", "troupe"), ConnectorValue("Authorization", "Bearer new"))), moved)
    }

    @Test
    fun `a name to offer comes from the address`() {
        assertEquals("Linear", nameFor("mcp.linear.app"))
        assertEquals("Example", nameFor("https://api.example.com/mcp"))
        assertEquals("Localhost", nameFor("http://localhost:3000"))
        assertEquals("10.0.0.4", nameFor("http://10.0.0.4:3000"))
        assertNull(nameFor("nothing here"))
    }

    @Test
    fun `the short line and the command never hold a key`() {
        assertEquals("mcp.example.com:8443", ConnectorLaunch.Remote("https://me:pw@MCP.example.com:8443/s/SECRET?k=SECRET").shortAddress())
        assertEquals("npx @acme/notes", ConnectorLaunch.Command("/usr/bin/npx", listOf("-y", "@acme/notes")).shortAddress())
        assertEquals("node server.js", ConnectorLaunch.Command("node", listOf("/home/me/server.js")).shortAddress())
        assertEquals("notes", ConnectorLaunch.Command("notes", listOf("--api-key", "SECRET")).shortAddress())
        assertEquals(
            listOf("notes", "--api-key", "••••", "--token=••••", "https://••••@x.example/y?••••", "--region", "eu"),
            ConnectorLaunch.Command("notes", listOf("--api-key", "SECRET", "--token=SECRET", "https://me:SECRET@x.example/y?a=SECRET", "--region", "eu")).shownLines(),
        )
    }

    @Test
    fun `the catalog says why something cannot be added`() {
        fun item(state: String, reason: CatalogReason? = null, option: InstallChoice? = null) =
            CatalogItem("a/b", version = "1", state = state, reason = reason, defaultOption = option)
        assertNull(item("installable", option = InstallChoice("remote", 0)).cannot("Studio"))
        assertEquals("Install Docker on Studio first.", item("needs-runtime", CatalogReason("needs-runtime", runtime = "docker")).cannot("Studio"))
        assertEquals("The catalog has only its source code.", item("source-only").cannot("Studio"))
        assertEquals("Troupe cannot install it.", item("unsupported", CatalogReason("something-new")).cannot("Studio"))
    }
}
