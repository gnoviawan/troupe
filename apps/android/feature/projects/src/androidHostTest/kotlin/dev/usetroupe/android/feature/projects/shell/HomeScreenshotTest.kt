package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.RaisedCard
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.model.ChatAsk
import dev.usetroupe.android.core.model.ChatDetail
import dev.usetroupe.android.core.model.ChatStep
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** One state of Home. The first ones have the id of the mockup screen they match. */
enum class HomePage(val home: HomeUi, val scope: ScopeUi = ScopeUi("All chats", "Studio"), val placeholder: String = "New task in troupe-web") {
    A_NOW(HomeSamples.home(HomeSamples.input(details = emptyMap()))),
    A(HomeSamples.home()),
    LONG(HomeSamples.home(HomeSamples.input(HomeSamples.withScript))),
    QUIET(HomeSamples.home(HomeSamples.input(HomeSamples.resting))),
    FIRST(HomeSamples.home(HomeSamples.input(emptyList()))),
    OFF(
        HomeSamples.home(HomeSamples.input(HomeSamples.resting).copy(away = true)),
        ScopeUi("All chats", "Studio", ScopeLink.Offline),
        "Sends when Studio is back",
    ),
    ONE_WAITS(HomeSamples.home(HomeSamples.input(HomeSamples.chats.filter { it.id != "footer" && it.id != "hooks" }))),
    TWELVE_WAIT(HomeSamples.home(HomeSamples.input(manyWaiting(12), manyWaiting(12).filter { it.status == RowStatus.NeedsYou }.associate { it.id to ChatDetail(ask = HomeSamples.command(it.id, "bun test")) }))),
    ALLOWED(HomeSamples.home(HomeSamples.input(answers = answer { HomeAnswer.Told(it, Said("Allowed once", Said.Icon.Allowed)) }))),
    LOST(HomeSamples.home(HomeSamples.input(answers = answer { HomeAnswer.Failed(it, "No reply came back. Your answer may not have arrived.") }))),
    QUESTION(HomeSamples.home(HomeSamples.input(HomeSamples.chats.filter { it.id != "cache" }))),
    ONE_PROJECT(HomeSamples.home(HomeSamples.input().copy(filter = ChatFilter.Project("api-server"))), ScopeUi("api-server", "Studio", branch = "main")),
    EMPTY(HomeSamples.home(HomeSamples.input(HomeSamples.chats.filter { it.projectId != "docs-site" }).copy(filter = ChatFilter.Project("docs-site"))), ScopeUi("docs-site", "Studio", branch = "main")),
    LOADING(HomeUi()),
    AWAY_NOTHING_KEPT(HomeUi(HomeBody.Away("Studio")), ScopeUi("All chats", "Studio", ScopeLink.Offline), "Studio is offline"),
    B(HomeSamples.home(HomeSamples.byProject)),
    C(HomeSamples.home(HomeSamples.input().copy(view = HomeView.Focus))),
    C_LONG(HomeSamples.home(HomeSamples.input(HomeSamples.withScript).copy(view = HomeView.Focus))),
    C_WORKING(HomeSamples.home(HomeSamples.input(HomeSamples.chats.filter { it.status == RowStatus.Working || it.status == RowStatus.Idle }).copy(view = HomeView.Focus))),
    C_FAILED(HomeSamples.home(HomeSamples.input(HomeSamples.chats.filter { it.status == RowStatus.Failed || it.status == RowStatus.Idle }).copy(view = HomeView.Focus))),
    C_NOW(HomeSamples.home(HomeSamples.input(details = emptyMap()).copy(view = HomeView.Focus))),
    LONG_WORDS(HomeSamples.home(HomeSamples.input(longWords(), longWordsDetails()))),
    B_LONG_WORDS(
        HomeSamples.home(
            HomeSamples.input(longWords()).copy(
                view = HomeView.ByProject,
                projects = listOf(ProjectEntry(id = PROJECT_40, name = PROJECT_40, isCurrent = true)),
                changes = mapOf(PROJECT_40 to DiffStat(12_840, 3_207)),
            ),
        ),
    ),
    C_LONG_WORDS(HomeSamples.home(HomeSamples.input(longWords(), longWordsDetails()).copy(view = HomeView.Focus))),
}

private fun answer(of: (ChatAsk) -> HomeAnswer) = mapOf("cache" to of(HomeSamples.details.getValue("cache").ask!!))

private fun manyWaiting(count: Int) = List(count) { HomeSamples.chat("w$it", "Task ${it + 1} of a long day", "troupe-web", RowStatus.NeedsYou, it * 60_000L) } +
    HomeSamples.chats.filter { it.status == RowStatus.Working }

private const val TITLE_90 = "Move the settings page to the new layout without losing what people typed into the old one"
private const val PROJECT_40 = "customer-portal-frontend-and-admin-tools"
private const val BRANCH_60 = "feature/settings-page-new-layout-keep-typed-text-and-undo-it"

private fun longWords() = listOf(
    HomeSamples.chat("a", TITLE_90, PROJECT_40, RowStatus.NeedsYou, 0),
    HomeSamples.chat("b", TITLE_90, PROJECT_40, RowStatus.NeedsYou, 60_000),
    HomeSamples.chat("c", TITLE_90, PROJECT_40, RowStatus.Working, 120_000),
    HomeSamples.chat("d", TITLE_90, PROJECT_40, RowStatus.Working, 180_000, branch = BRANCH_60),
    HomeSamples.chat("e", TITLE_90, PROJECT_40, RowStatus.Idle, 24 * 3_600_000L, unread = true),
)

private fun longWordsDetails() = mapOf(
    "a" to ChatDetail(ask = HomeSamples.command("a", "bun run build --filter customer-portal && bun test --coverage --bail 1")),
    "c" to ChatDetail(step = ChatStep("Reading src/pages/settings/notifications/preferences/email-digest-form.tsx")),
)

@RunWith(ParameterizedRobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class HomeScreenshotTest(private val page: HomePage) {
    @get:Rule
    val composeRule = createComposeRule()

    private fun capture(name: String, dark: Boolean = true, fontScale: Float = 1f) {
        val waiting = when (val body = page.home.body) {
            is HomeBody.Inbox -> body.groups.firstOrNull { it.kind == HomeGroupKind.NeedsYou }?.chats?.size ?: 0
            is HomeBody.Projects -> body.groups.sumOf { group -> group.chats.count { it.status == RowStatus.NeedsYou || it.status == RowStatus.Failed } }
            is HomeBody.Focus -> body.cards.count { it.row.status != RowStatus.Working }
            else -> 0
        }
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, fontScale)) {
                    HomeScreen(
                        scope = page.scope,
                        home = page.home,
                        onEvent = {},
                        onAnswer = { _, _, _ -> },
                        composer = { ComposerPlace(page.placeholder) },
                        accountInitials = "OC",
                        tabBar = { TroupeTabBar(current = Tab.Chats, attentionCount = waiting, onSelect = {}) },
                    )
                }
            }
        }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/home_${page.name.lowercase()}_$name.png")
    }

    @Test fun dark() = capture("dark")

    @Test fun light() = capture("light", dark = false)

    @Test
    @Config(qualifiers = "w360dp-h800dp-xhdpi")
    fun largeText() = capture("dark-font2", fontScale = 2f)

    companion object {
        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0}")
        fun pages(): List<Array<Any>> = HomePage.entries.map { arrayOf(it) }
    }
}

/** Where the app puts the shared composer. */
@Composable
internal fun ComposerPlace(text: String) {
    Box(Modifier.padding(top = 8.dp, bottom = 8.dp)) {
        RaisedCard(shape = TroupeRadii.DockShape) {
            Row(Modifier.fillMaxWidth().heightIn(min = 52.dp).padding(horizontal = 16.dp), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
                Icon(TroupeIcons.Plus, contentDescription = null, tint = TroupeTheme.colors.foreground, modifier = Modifier.size(20.dp))
                Text(text, style = TroupeTheme.typography.field, color = TroupeTheme.colors.mutedForeground, maxLines = 1)
            }
        }
    }
}
