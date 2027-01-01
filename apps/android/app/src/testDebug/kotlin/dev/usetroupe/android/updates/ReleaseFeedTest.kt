package dev.usetroupe.android.updates

import java.io.IOException
import kotlinx.coroutines.runBlocking
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import okhttp3.HttpUrl.Companion.toHttpUrl
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class ReleaseFeedTest {
    @get:Rule
    val temp = TemporaryFolder()

    private val github = MockWebServer()
    private val elsewhere = MockWebServer()
    private val sha = "24797f39647844e813e7453416d4d157ac8eaf2a798dec890983a18433a38fa8"
    private val feed by lazy { ReleaseFeed(github.url("/down").toString()) }

    @Before
    fun start() {
        github.start()
        elsewhere.start()
    }

    @After
    fun close() {
        github.close()
        elsewhere.close()
    }

    private fun says(body: String) = github.enqueue(MockResponse.Builder().body(body).build())

    private fun sendsTo(url: String) = github.enqueue(MockResponse.Builder().code(302).addHeader("Location", url).build())

    private fun latest() = runBlocking { feed.latest() }

    /** As `.github/scripts/android-nightly-json.sh` writes it. */
    @Test
    fun readsWhatTheNightlyJobWrote() {
        says(
            """
            {
              "versionCode": 1060,
              "versionName": "0.1.0-staging.60+abc1234",
              "commit": "deadbeef",
              "size": 17,
              "sha256": "$sha",
              "whatsNew": ["fix(android): say \"Allow\" \\ not \"OK\" (#1)", "feat: \"}, {\"versionCode\": 9"]
            }
            """.trimIndent(),
        )
        val release = latest()
        assertEquals(Release(1060, 17, sha, "0.1.0-staging.60+abc1234"), release)
        assertEquals(NewVersion(1060, 17, "60"), release.version)
        assertEquals("/down/troupe-staging.json", github.takeRequest().url.encodedPath)
    }

    @Test
    fun aNameWithoutABuildNumberIsCalledByItsCode() {
        for (name in listOf("", "0.2.0", "0.1.0-staging", "0.1.0-staging.60 now!")) {
            assertEquals(name, NewVersion(1060, 17, "1060"), Release(1060, 17, sha, name).version)
        }
    }

    @Test
    fun followsGithubToItsOwnServers() {
        sendsTo("/files/1")
        says("the app")
        val file = temp.newFile()
        runBlocking { feed.download(file, atMost = 100) }
        assertEquals("the app", file.readText())
        assertEquals("/down/troupe-staging.apk", github.takeRequest().url.encodedPath)
    }

    @Test
    fun goesNowhereElse() {
        for (place in listOf(elsewhere.url("/app.apk").toString(), "http://objects.githubusercontent.com/app.apk", "https://githubusercontent.com.example.org/app.apk")) {
            sendsTo(place)
            val refused = assertThrows(place, IOException::class.java) { runBlocking { feed.download(temp.newFile(), atMost = 100) } }
            assertEquals("An update does not come from ${place.toHttpUrl().host}", refused.message)
        }
        assertEquals(0, elsewhere.requestCount)
    }

    @Test
    fun aFileThatIsGoneIsBetweenTwoVersions() {
        github.enqueue(MockResponse.Builder().code(404).build())
        assertThrows(UpdateFeed.NotThere::class.java) { latest() }
    }

    @Test
    fun whatMakesNoSenseIsNoVersion() {
        val bodies = listOf(
            "<html>sign in</html>",
            "{}",
            """{"versionCode": 0, "size": 17, "sha256": "$sha"}""",
            """{"versionCode": 99999999999, "size": 17, "sha256": "$sha"}""",
            """{"versionCode": 1060, "size": 99999999999, "sha256": "$sha"}""",
            """{"versionCode": 1060, "size": 17, "sha256": "../../files/$sha"}""",
            """{"versionCode": 1060, "size": 17, "sha256": "$sha", "x": "${"x".repeat(70_000)}"}""",
        )
        for (body in bodies) {
            says(body)
            assertThrows(body.take(90), IOException::class.java) { latest() }
        }
    }

    @Test
    fun aFileLargerThanItWasSaidToBeIsNotReadToItsEnd() {
        says("x".repeat(3_000_000))
        val file = temp.newFile()
        runBlocking { feed.download(file, atMost = 100) }
        assertEquals("it is seen to be too large", true, file.length() in 101..100_000)
    }
}
