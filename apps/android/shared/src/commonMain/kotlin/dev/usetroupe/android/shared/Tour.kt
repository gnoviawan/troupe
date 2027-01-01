package dev.usetroupe.android.shared

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.AgentLogo
import dev.usetroupe.android.core.design.AgentLogoSpec
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.CommandBox
import dev.usetroupe.android.core.design.HeaderAction
import dev.usetroupe.android.core.design.ListRow
import dev.usetroupe.android.core.design.LocalProjectLooks
import dev.usetroupe.android.core.design.PageHeader
import dev.usetroupe.android.core.design.ProjectLook
import dev.usetroupe.android.core.design.ProjectLooks
import dev.usetroupe.android.core.design.ProjectTile
import dev.usetroupe.android.core.design.RaisedCard
import dev.usetroupe.android.core.design.RowMark
import dev.usetroupe.android.core.design.RowWeight
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.ConfirmSheet
import dev.usetroupe.android.core.design.sheet.SheetLayer
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.SheetSearchField
import dev.usetroupe.android.core.design.sheet.SheetWindow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import kotlinx.coroutines.delay

/** The parts of the design system on one page, until the real screens move in here. */
@Composable
internal fun Tour(dark: Boolean, onDark: (Boolean) -> Unit) {
    var sheet by rememberSaveable { mutableStateOf(false) }
    var languages by rememberSaveable { mutableStateOf(false) }
    CompositionLocalProvider(LocalProjectLooks provides TourLooks) {
        SheetLayer {
            Column(Modifier.fillMaxSize().background(TroupeTheme.colors.background).statusBarsPadding()) {
                PageHeader("Troupe", line = "On this iPhone", lineDot = TroupeTheme.colors.connection) {
                    HeaderAction(TroupeIcons.Palette, if (dark) "Light theme" else "Dark theme", { onDark(!dark) })
                    HeaderAction(TroupeIcons.Layers, "Open the sheet", { sheet = true })
                }
                LazyColumn(Modifier.weight(1f), contentPadding = WindowInsets.navigationBars.asPaddingValues()) {
                    item("chats") { Chats() }
                    item("type") { Type() }
                    item("colours") { Colours() }
                    item("buttons") { Buttons(onWindow = { languages = true }) }
                    item("agents") { Agents() }
                    item("projects") { SectionLabel("Projects", count = Projects.size) }
                    items(Projects, key = { it.id }) { ProjectRow(it) }
                    item("older") { SectionLabel("Older chats") }
                    items(40, key = { "older $it" }) { n -> ListRow("Chat number ${n + 1}", {}, weight = RowWeight.Old, meta = "${n + 2}d", strong = "docs-site", quiet = "Done") }
                }
            }
            TourSheet(sheet) { sheet = false }
            SheetInAWindow(languages) { languages = false }
        }
    }
}

@Composable
private fun Part(name: String, content: @Composable ColumnScope.() -> Unit) {
    SectionLabel(name)
    Column(Modifier.fillMaxWidth().padding(start = TroupeLayout.TextEdge, end = TroupeLayout.RowEnd), Arrangement.spacedBy(10.dp), content = content)
}

@Composable
private fun Chats() = Column {
    val colors = TroupeTheme.colors
    SectionLabel("Needs you", count = 2)
    // As `HomePage` of :core:design's tests, so the two phones can lie side by side.
    RaisedCard(Modifier.padding(top = 2.dp, bottom = 6.dp), padding = PaddingValues(top = 4.dp, bottom = 12.dp)) {
        ListRow("Clean up the build cache", {}, mark = RowMark.Dot(colors.warning, "Needs you"), weight = RowWeight.Unread, meta = "now", strong = "troupe-web", quiet = "Wants to run a command")
        CommandBox("rm -rf dist .turbo && bun run build", Modifier.padding(horizontal = 20.dp), maxLines = 2)
        ButtonRow(Modifier.padding(start = 14.dp, top = 12.dp, end = 14.dp)) {
            TroupeButton("Allow once", {}, size = TroupeButtonSize.Phone)
            TroupeButton("Reject", {}, size = TroupeButtonSize.Phone, variant = TroupeButtonVariant.Secondary)
        }
    }
    ListRow("Pick the footer for signup", {}, mark = RowMark.Dot(colors.warning, "Needs you"), meta = "4m", strong = "troupe-web", quiet = "Which footer should I keep?")
    SectionLabel("Working")
    ListRow(
        "Fix the flaky login test",
        {},
        mark = RowMark.Spinner("Working"),
        meta = "2m",
        strong = "api-server",
        quiet = "Editing routes/upload.ts and then every other file under it",
        glyph = { AgentLogo(AgentLogoSpec("claude-acp"), 13.dp) {} },
    )
    ListRow("Add dark mode to settings", {}, mark = RowMark.Dot(colors.primary, "Unread"), weight = RowWeight.Unread, meta = "1h", strong = "troupe-web", quiet = "Done, 6 files changed")
}

@Composable
private fun Type() = Part("Type") {
    val type = TroupeTheme.typography
    @Composable
    fun line(words: String, style: TextStyle) = Text(words, style = style, color = TroupeTheme.colors.foreground)
    line("What should we do in webapp?", type.hero)
    line("All chats, page title", type.pageTitle)
    line("Body: Agile 1469, a4 6 9, Il1 0O", type.body)
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        listOf("Regular" to FontWeight.Normal, "Medium" to FontWeight.Medium, "Semi" to FontWeight.SemiBold, "Bold" to FontWeight.Bold)
            .forEach { (name, weight) -> line(name, type.body.copy(fontWeight = weight)) }
        line("Italic", type.body.copy(fontStyle = FontStyle.Italic))
    }
    line("0123456789, tabular 11:11", type.numeric)
    line("val code = \"Paper Mono\" // 0O", type.code)
}

@Composable
private fun Colours() = Part("Colours") {
    val colors = TroupeTheme.colors
    val swatches = listOf(
        "background" to colors.background,
        "card" to colors.card,
        "popover" to colors.popover,
        "muted" to colors.muted,
        "foreground" to colors.foreground,
        "primary" to colors.primary,
        "connection" to colors.connection,
        "warning" to colors.warning,
        "destructive" to colors.destructive,
        "done" to colors.done,
    )
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp), maxItemsInEachRow = 5) {
        swatches.forEach { (name, color) -> Swatch(name, color) }
    }
}

@Composable
private fun Swatch(name: String, color: Color) = Column(Modifier.width(60.dp), horizontalAlignment = Alignment.CenterHorizontally) {
    Box(Modifier.size(44.dp).background(TroupeTheme.colors.border, TroupeRadii.LgShape).padding(1.dp).background(color, TroupeRadii.LgShape))
    Text(name, style = TroupeTheme.typography.meta, color = TroupeTheme.colors.mutedForeground, maxLines = 1, overflow = TextOverflow.Ellipsis)
}

@Composable
private fun Buttons(onWindow: () -> Unit) = Part("Buttons") {
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        TroupeButton("Primary", {}, leadingIcon = TroupeIcons.Plus)
        TroupeButton("Secondary", {}, variant = TroupeButtonVariant.Secondary)
        TroupeButton("Ghost", {}, variant = TroupeButtonVariant.Ghost)
    }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        TroupeButton("Delete", {}, variant = TroupeButtonVariant.Destructive)
        TroupeButton("Disabled", {}, enabled = false)
        TroupeButton("Small", {}, variant = TroupeButtonVariant.Secondary, size = TroupeButtonSize.Sm)
    }
    TroupeButton("Sheet in a window", onWindow, variant = TroupeButtonVariant.Secondary)
}

private val Agents = listOf(
    "claude-acp", "codex-acp", "gemini", "cursor", "opencode", "github-copilot-cli", "goose", "kimi", "mistral-vibe", "devin", "cline",
    "grok-build", "junie", "kilo", "kiro", "fast-agent", "sigit", "nova", "auggie", "amp-acp",
)

@Composable
private fun Agents() = Part("Agents") {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Agents.forEach { id ->
            Box(Modifier.size(40.dp).background(TroupeTheme.colors.card, TroupeRadii.XlShape), contentAlignment = Alignment.Center) {
                AgentLogo(AgentLogoSpec(id), 24.dp) { Text("?", color = TroupeTheme.colors.destructive) }
            }
        }
    }
}

private class Project(val id: String, val name: String, val look: ProjectLook, val folder: String)

private fun svg(body: String) = "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 32 32'>$body</svg>"

private val Projects = listOf(
    Project("web", "troupe-web", ProjectLook(svg("<style>.a{fill:%23ff6600}</style><rect class='a' width='32' height='32'/><path d='M8 23 16 7l8 16z' fill='%23fff'/>")), "~/code/troupe-web"),
    Project("api", "api-server", ProjectLook(color = "purple"), "~/code/api-server"),
    Project("docs", "docs-site", ProjectLook(color = "green"), "~/code/docs-site"),
    Project("ink", "ink", ProjectLook(svg("<circle cx='16' cy='16' r='9' fill='%23000'/>")), "~/code/ink"),
    Project("billing", "billing-api", ProjectLook(), "~/code/billing-api"),
    Project("rocket", "\uD83D\uDE80 launch", ProjectLook(color = "cyan"), "~/code/launch"),
)

private object TourLooks : ProjectLooks {
    @Composable
    override fun of(projectId: String): ProjectLook = Projects.firstOrNull { it.id == projectId }?.look ?: ProjectLook()
}

@Composable
private fun ProjectRow(project: Project, onClick: () -> Unit = {}) =
    SheetRow(project.name, subtitle = project.folder, leading = { ProjectTile(project.id, project.name) }, chevron = true, onClick = onClick)

@Composable
private fun TourSheet(visible: Boolean, onDismiss: () -> Unit) {
    var opened by rememberSaveable { mutableStateOf<String?>(null) }
    var words by rememberSaveable { mutableStateOf("") }
    var removing by rememberSaveable { mutableStateOf(false) }
    val project = Projects.firstOrNull { it.id == opened }
    TroupeMobileSheet(
        visible = visible,
        onDismissRequest = {
            onDismiss()
            opened = null
            words = ""
        },
        title = project?.name ?: "Projects",
        path = listOfNotNull(opened),
        onBack = { opened = null },
        bodyPadding = PaddingValues(0.dp),
        bodySpacing = 0.dp,
        // The search leaves only some of the rows.
        tall = { it == null },
        pinned = { route ->
            if (route == null) SheetSearchField(words, { words = it }, placeholder = "Search projects", label = "Search projects", modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp))
        },
    ) { route ->
        if (route == null) {
            Projects.filter { words in it.name }.forEach { one -> ProjectRow(one) { opened = one.id } }
            repeat(if (words.isEmpty()) 14 else 0) { SheetRow("Archived project ${it + 1}", icon = TroupeIcons.Folder, onClick = {}) }
        } else {
            SheetRow("New chat here", icon = TroupeIcons.ChatEdit, onClick = {})
            SheetRow("Files", icon = TroupeIcons.Folder, value = "128", chevron = true, onClick = {})
            SheetRow("Ask before edits", selected = true, onClick = {})
            SheetRow("Remove the project", icon = TroupeIcons.Trash2, onClick = { removing = true })
            ConfirmSheet(removing, { removing = false }, question = "Remove it from the list?", confirmLabel = "Remove", onConfirm = { removing = false }, destructive = true)
        }
    }
}

/** As the dictation row opens its languages: in a window of its own, which goes when the sheet has slid out. */
@Composable
private fun SheetInAWindow(visible: Boolean, onDismiss: () -> Unit) {
    var open by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(visible) {
        if (!visible) delay(TroupeDurations.SHEET_CLOSE.toLong())
        open = visible
    }
    if (!open) return
    var words by rememberSaveable { mutableStateOf("") }
    SheetWindow(onDismiss) {
        TroupeMobileSheet(
            visible,
            onDismiss,
            title = "Dictation language",
            bodyPadding = PaddingValues(0.dp),
            bodySpacing = 0.dp,
            pinned = {
                SheetSearchField(words, { words = it }, placeholder = "Search languages", label = "Search languages", modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp))
            },
        ) {
            listOf("English", "Bahasa Indonesia", "Deutsch").filter { it.contains(words, ignoreCase = true) }
                .forEach { SheetRow(it, selected = it == "English", onClick = onDismiss) }
        }
    }
}
