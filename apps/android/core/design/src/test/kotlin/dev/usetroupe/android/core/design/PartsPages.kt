package dev.usetroupe.android.core.design

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.SheetSwitchRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet

/** The parts, put together like the mockup screens that show them, so the two can lie side by side. */
enum class PartsPage(val content: @Composable () -> Unit) {
    Home({ HomePage() }),
    Settings({ SettingsPage() }),
    Connector({ ConnectorPage() }),
    Files({ FilesPage() }),
    Command({ CommandPage() }),
    Controls({ ControlsPage() }),
    Model({ ModelPage() }),
    Scope({ ScopePage() }),
    ChatMenu({ ChatMenuPage() }),
    ShowAll({ ShowAllPage() }),
    Toast({ ToastPage() }),
}

@Composable
private fun Page(content: @Composable () -> Unit) {
    Column(Modifier.fillMaxSize().background(TroupeTheme.colors.background).verticalScroll(rememberScrollState())) { content() }
}

@Composable
private fun HomePage() = Page {
    val colors = TroupeTheme.colors
    val needs = RowMark.Dot(colors.warning, "Needs you")
    PageHeader("All chats", line = "Studio", lineDot = colors.connection) { HeaderAction(TroupeIcons.Search, "Search chats", {}) }
    SectionLabel("Needs you", count = 3)
    RaisedCard(Modifier.padding(top = 2.dp, bottom = 6.dp), padding = PaddingValues(top = 4.dp, bottom = 12.dp)) {
        ListRow("Clean up the build cache", {}, mark = needs, weight = RowWeight.Unread, meta = "now", strong = "troupe-web", quiet = "Wants to run a command")
        CommandBox("rm -rf dist .turbo && bun run build", Modifier.padding(horizontal = 20.dp), maxLines = 2)
        ButtonRow(Modifier.padding(start = 14.dp, top = 12.dp, end = 14.dp)) {
            TroupeButton("Allow once", {}, size = TroupeButtonSize.Phone)
            TroupeButton("Reject", {}, size = TroupeButtonSize.Phone, variant = TroupeButtonVariant.Secondary)
        }
    }
    ListRow("Pick the footer for signup", {}, mark = needs, meta = "4m", strong = "troupe-web", quiet = "Which footer should I keep?")
    ListRow(
        "Billing webhook retries",
        {},
        mark = RowMark.Glyph(TroupeIcons.AlertCircle, colors.destructive, label = "Failed"),
        meta = "22m",
        strong = "billing-api",
        quiet = "Usage limit, resets 18:40",
        quietColor = colors.destructive,
    )
    SectionLabel("Working")
    ListRow("Fix the flaky login test", {}, mark = RowMark.Spinner("Working"), meta = "2m", strong = "api-server", quiet = "Running the test suite")
    ListRow("Rate limit the upload route", {}, mark = RowMark.Spinner("Working"), meta = "6m", strong = "api-server", quiet = "Editing routes/upload.ts and then every other file under it")
    SectionLabel("Today")
    ListRow("Add dark mode to settings", {}, mark = RowMark.Dot(colors.primary, "Unread"), weight = RowWeight.Unread, meta = "1h", strong = "troupe-web", quiet = "Done, 6 files changed")
    ListRow("Quick question about regex", {}, weight = RowWeight.Old, meta = "2h", strong = "Quick chat", quiet = "Use a lookahead for that")
    ListRow("Write the release notes", {}, weight = RowWeight.Old, meta = "5h", strong = "docs-site", quiet = "Draft is in CHANGELOG.md")
    SectionLabel("One line")
    ListRow("Upgrade to the newest version of everything in the project", {}, mark = RowMark.Glyph(TroupeIcons.Pin, size = 12.dp, label = "Pinned"), weight = RowWeight.Old, meta = "14:20")
}

@Composable
private fun SettingsPage() = Page {
    val colors = TroupeTheme.colors
    val warn: (String) -> AnnotatedString = { text -> buildAnnotatedString { withStyle(SpanStyle(color = colors.warning)) { append(text) } } }
    PageHeader("Settings", onBack = {})
    SheetRow(
        "octo",
        subtitle = "Signed in with GitHub",
        leading = {
            Box(Modifier.size(40.dp).background(colors.muted, TroupeRadii.Full), contentAlignment = Alignment.Center) {
                Text("OC", style = TroupeTheme.typography.listTitle, color = colors.foreground, softWrap = false)
            }
        },
        chevron = true,
        onClick = {},
    )
    SectionLink("Studio", {}, lamp = colors.connection)
    SheetRow("Connectors", icon = TroupeIcons.Plug, value = "4 on", chevron = true, onClick = {})
    SheetRow("Agents", icon = TroupeIcons.Bot, value = warn("1 needs sign-in"), chevron = true, onClick = {})
    SheetRow("Accounts and usage", icon = TroupeIcons.KeyRound, value = "71% used", chevron = true, onClick = {})
    SheetRow("Skills", icon = TroupeIcons.Sparkles, value = "18", chevron = true, onClick = {})
    SheetRow("Subagents", icon = TroupeIcons.Layers, value = "Up to 4", chevron = true, onClick = {})
    SheetRow("Projects", icon = TroupeIcons.Folder, value = "4", chevron = true, onClick = {})
    SheetRow("Devices", icon = TroupeIcons.Smartphone, value = warn("1 waiting"), chevron = true, onClick = {})
    SheetSwitchRow("Cards in replies", true, {}, subtitle = "Charts and forms instead of plain text", icon = TroupeIcons.Canvas)
    SectionLabel("This phone", top = 20.dp)
    SheetRow("Notifications", icon = TroupeIcons.Bell, value = "Needs you, failed", chevron = true, onClick = {})
    SheetRow("Appearance", icon = TroupeIcons.Palette, value = "System", chevron = true, onClick = {})
    SheetRow("Dictation", icon = PhoneIcons.Mic, value = "English", chevron = true, onClick = {})
    SectionLabel("Help", top = 20.dp)
    SheetRow("Report a bug", icon = TroupeIcons.Bug, chevron = true, onClick = {})
    SheetRow("About", icon = TroupeIcons.Info, value = "0.7.2", chevron = true, onClick = {})
}

@Composable
private fun ConnectorPage() = Page {
    PageHeader("Linear", onBack = {}) { HeaderAction(TroupeIcons.MoreHorizontal, "More", {}) }
    RowNote("Every agent here can use these. A change counts for the next chat you start.")
    SheetSwitchRow("Use in chats", true, {}, subtitle = "From the next chat on")
    SheetRow("Works with", subtitle = "Not supported by OpenCode", value = "3 agents")
    SheetRow("Address and keys", chevron = true, onClick = {})
    SheetRow(
        "Linear",
        subtitle = "mcp.linear.app",
        leading = { RowTile { Icon(TroupeIcons.Plug, null, Modifier.size(17.dp), TroupeTheme.colors.secondaryForeground) } },
        end = { TroupeSwitch(false, {}, "Use Linear in chats") },
        onClick = {},
    )
    RowDivider()
    SheetRow("Remove", danger = true, onClick = {})
    SectionLabel("When this phone can only watch")
    SheetSwitchRow("Use in chats", true, {}, subtitle = "From the next chat on", enabled = false, reason = "This phone can only watch")
    SheetSwitchRow("Cards in replies", false, {}, enabled = false, reason = "This phone can only watch")
    SheetRow("Restart chat", icon = TroupeIcons.RotateCw, enabled = false, reason = "Studio is offline. It works again when Studio is back.", onClick = {})
}

@Composable
private fun FilesPage() = Page {
    val colors = TroupeTheme.colors
    fun stat(added: Int, removed: Int) = buildAnnotatedString {
        if (added > 0) withStyle(SpanStyle(color = colors.diffAddedForeground)) { append("+$added ") }
        if (removed > 0) withStyle(SpanStyle(color = colors.destructive)) { append("−$removed") }
    }
    PageHeader("troupe-web", line = "Studio · main", lineDot = colors.connection) {
        HeaderAction(TroupeIcons.Search, "Search files", {})
        HeaderAction(TroupeIcons.MoreHorizontal, "More", {})
    }
    Segment(
        listOf(SegmentOption(0, "Changes", 6), SegmentOption(1, "All files")),
        selected = 0,
        onSelect = {},
        label = "Show",
        modifier = Modifier.padding(start = 20.dp, top = 2.dp, end = 20.dp, bottom = 6.dp),
    )
    SectionLabel("5 of 6 in the commit", end = "All", onEndClick = {})
    listOf(
        Triple("settings.tsx", "src/pages", stat(86, 12) to "M"),
        Triple("theme.css", "src/styles", stat(64, 20) to "M"),
        Triple("toggle.tsx", "src/ui", stat(38, 0) to "A"),
        Triple("old-theme.css", "src/styles", stat(0, 2) to "D"),
    ).forEach { (name, folder, change) ->
        ListRow(
            name,
            {},
            meta = change.first,
            quiet = folder,
            leading = { TickBox(change.second != "D", {}, "$name in the commit") },
            trailing = {
                Text(change.second, style = TroupeTheme.typography.meta, color = colors.diffModified, textAlign = TextAlign.Center, modifier = Modifier.width(18.dp).alignByBaseline())
            },
        )
    }
}

private val LongCommand = """
    cd ~/code/troupe-web/apps/landing && python3 - <<'PY'
    import json, re
    from pathlib import Path

    root = Path("content/pages")
    links = {}
    for page in sorted(root.rglob("*.mdx")):
        links[page.name] = re.findall(r"\]\((/[^)]*)\)", page.read_text())
    print(json.dumps(links, indent=2))
    PY
""".trimIndent()

@Composable
private fun CommandPage() = Page {
    PageHeader("Check every link on the landing page", onBack = {}, line = "troupe-web · main · Needs you")
    RaisedCard(padding = RaisedCardPadding, shape = TroupeRadii.DockShape) {
        val colors = TroupeTheme.colors
        CardTitle("Run this command?", mark = RowMark.Dot(colors.warning, "Needs you"))
        Text("in troupe-web", style = TroupeTheme.typography.listSecond, color = colors.mutedForeground)
        CommandBox(LongCommand, Modifier.padding(top = 9.dp))
        ButtonRow(Modifier.padding(top = 12.dp)) {
            TroupeButton("Allow once", {}, size = TroupeButtonSize.Phone)
            TroupeButton("Always", {}, size = TroupeButtonSize.Phone, variant = TroupeButtonVariant.Secondary)
            TroupeButton("Reject", {}, size = TroupeButtonSize.Phone, variant = TroupeButtonVariant.Secondary)
        }
    }
    SectionLabel("With line numbers")
    CommandBox(LongCommand, Modifier.padding(horizontal = 20.dp), maxLines = 40, lineNumbers = true)
}

@Composable
private fun ControlsPage() = Page {
    val colors = TroupeTheme.colors
    PageHeader("Controls", onBack = {})
    SearchField("", {}, "Search skills", "Search skills", Modifier.padding(bottom = 12.dp))
    SearchField("rev", {}, "Search skills", "Search skills", Modifier.padding(bottom = 12.dp))
    SectionLink("Laptop", {}, Modifier.padding(bottom = 12.dp), lamp = colors.mutedForeground, state = "Offline")
    Column(Modifier.padding(horizontal = 20.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        ButtonRow {
            TroupeButton("Add a connector", {}, size = TroupeButtonSize.Phone, leadingIcon = TroupeIcons.Plus)
            TroupeButton("Not now", {}, size = TroupeButtonSize.Phone, variant = TroupeButtonVariant.Ghost)
        }
        ButtonRow {
            TroupeButton("Remove", {}, size = TroupeButtonSize.Phone, variant = TroupeButtonVariant.Destructive)
            TroupeButton("Commit", {}, size = TroupeButtonSize.Phone, enabled = false)
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            TroupeButton("Compact", {}, size = TroupeButtonSize.PhoneSmall, variant = TroupeButtonVariant.Secondary)
            TroupeButton("Sign in", {}, size = TroupeButtonSize.PhoneSmall)
        }
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
            TroupeSwitch(true, {}, "On")
            TroupeSwitch(false, {}, "Off")
            TroupeSwitch(true, {}, "On, disabled", enabled = false)
            TroupeSwitch(false, {}, "Off, disabled", enabled = false)
            TickBox(true, {}, "Ticked")
            TickBox(false, {}, "Not ticked")
            TickBox(true, {}, "Ticked, disabled", enabled = false)
        }
        Segment(listOf("Inbox", "By project", "Focus").map { SegmentOption(it, it) }, "By project", {}, "View")
        Segment(listOf("Low", "Medium", "High", "Max").map { SegmentOption(it, it) }, "High", {}, "Effort", enabled = false)
        Text("5-hour limit, 71% used, resets 18:40", style = TroupeTheme.typography.listSecond, color = colors.mutedForeground)
        UsageBar(0.71f, "5-hour limit")
        Text("Weekly limit, 93% used, close to the limit", style = TroupeTheme.typography.listSecond, color = colors.warning)
        UsageBar(0.93f, "Weekly limit", warn = true)
    }
    RaisedCard(Modifier.padding(top = 20.dp), padding = RaisedCardPadding, animateHeight = true) {
        CardTitle("Run the tests of the whole workspace?", mark = RowMark.Dot(colors.warning, "Needs you"))
        ButtonRow(Modifier.padding(top = 12.dp)) {
            TroupeButton("Yes", {}, size = TroupeButtonSize.Phone)
            TroupeButton("Yes, and don't ask again for bun run test commands in this project", {}, size = TroupeButtonSize.Phone, variant = TroupeButtonVariant.Secondary)
            TroupeButton("No", {}, size = TroupeButtonSize.Phone, variant = TroupeButtonVariant.Secondary)
        }
    }
}

@Composable
private fun ModelPage() = Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) {
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = {},
        title = "Model",
        bodyPadding = PaddingValues(0.dp),
        bodySpacing = 0.dp,
    ) {
        SheetRow("Opus 5.6", subtitle = "For hard, long work", selected = true, onClick = {})
        SheetRow("Sonnet 5.6", subtitle = "Fast, good for most work", selected = false, onClick = {})
        SheetRow("Haiku 5.5", subtitle = "Quick and light", selected = false, onClick = {})
        SectionLabel("Effort", top = 14.dp)
        Segment(
            listOf("Low", "Medium", "High", "Max").map { SegmentOption(it, it) },
            "High",
            {},
            "Effort",
            Modifier.padding(start = TroupeLayout.SheetInset, top = 4.dp, end = TroupeLayout.SheetInset, bottom = 6.dp),
        )
        SheetRow(
            "Context",
            subtitle = "62k of 200k used",
            end = { TroupeButton("Compact", {}, size = TroupeButtonSize.PhoneSmall, variant = TroupeButtonVariant.Secondary) },
        )
        SheetRow("Work account", subtitle = "5-hour limit, 71% used, resets 18:40")
        UsageBar(0.71f, "5-hour limit", Modifier.padding(horizontal = 24.dp))
    }
}

@Composable
private fun ScopePage() = Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) {
    val colors = TroupeTheme.colors
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = {},
        title = "Show",
        bodyPadding = PaddingValues(0.dp),
        bodySpacing = 0.dp,
        actions = { HeaderAction(TroupeIcons.Settings, "Settings", {}) },
    ) {
        val states = buildAnnotatedString {
            withStyle(SpanStyle(color = colors.warning)) { append("3 need you") }
            append(", 2 working")
        }
        SheetRow("All chats", subtitle = states, leading = { RowTile { Icon(TroupeIcons.Layers, null, Modifier.size(17.dp), colors.secondaryForeground) } }, selected = true, onClick = {})
        listOf("troupe-web" to "2 need you", "api-server" to "2 working", "billing-api" to "1 needs you", "docs-site" to "2 chats").forEach { (name, state) ->
            SheetRow(
                name,
                subtitle = state,
                leading = { RowTile { Text(name.take(1).uppercase(), style = TroupeTheme.typography.control, color = colors.secondaryForeground) } },
                selected = false,
                onClick = {},
            )
        }
        SectionLabel("View", top = 14.dp)
        Segment(
            listOf("Inbox", "By project", "Focus").map { SegmentOption(it, it) },
            "Inbox",
            {},
            "View",
            Modifier.padding(start = TroupeLayout.SheetInset, top = 4.dp, end = TroupeLayout.SheetInset),
        )
    }
}

@Composable
private fun ChatMenuPage() = Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) {
    TroupeMobileSheet(visible = true, onDismissRequest = {}, title = "Add dark mode to settings", bodyPadding = PaddingValues(0.dp), bodySpacing = 0.dp) {
        SheetRow("Pin", icon = TroupeIcons.Pin, onClick = {})
        SheetRow("Rename", icon = TroupeIcons.Edit, onClick = {})
        SheetRow("Open files", icon = TroupeIcons.Folder, value = "troupe-web", onClick = {})
        SheetRow("Open terminal here", icon = TroupeIcons.TerminalSquare, onClick = {})
        SheetRow("Archive", icon = TroupeIcons.Archive, onClick = {})
        SheetRow("More", icon = TroupeIcons.MoreHorizontal, onClick = {})
        RowDivider()
        SheetRow("Delete chat", icon = TroupeIcons.Trash2, danger = true, onClick = {})
    }
}

@Composable
private fun ShowAllPage() = Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) {
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = {},
        title = "The whole command",
        path = listOf("review"),
        bodyPadding = PaddingValues(horizontal = 20.dp),
        tall = { true },
        footer = {
            ButtonRow {
                TroupeButton("Allow once", {}, size = TroupeButtonSize.Phone)
                TroupeButton("Reject", {}, size = TroupeButtonSize.Phone, variant = TroupeButtonVariant.Secondary)
            }
        },
    ) { CommandBox(List(6) { LongCommand }.joinToString("\n"), maxLines = 1_000, lineNumbers = true) }
}

@Composable
private fun ToastPage() = Box(Modifier.fillMaxSize()) {
    Page {
        ListRow("Add dark mode to settings", {}, Modifier.testTag("swiped").swipeAway("Archive", TroupeIcons.Archive, {}), meta = "1h", strong = "troupe-web", quiet = "Done, 6 files changed")
        ListRow("Write the release notes", {}, weight = RowWeight.Old, meta = "5h", strong = "docs-site", quiet = "Draft is in CHANGELOG.md")
    }
    TroupeToast(ToastMessage(1, "Archived", action = "Undo"), {}, Modifier.align(Alignment.BottomCenter).padding(bottom = 44.dp))
    TroupeToast(ToastMessage(2, "Could not archive. Studio is offline.", error = true), {}, Modifier.align(Alignment.BottomCenter).padding(bottom = 200.dp))
}
