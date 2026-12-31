package dev.usetroupe.android.feature.projects.shell

import dev.usetroupe.android.core.model.ChatAsk
import dev.usetroupe.android.core.model.ChatAskKind
import dev.usetroupe.android.core.model.ChatDetail
import dev.usetroupe.android.core.model.ChatFailure
import dev.usetroupe.android.core.model.ChatLastMessage
import dev.usetroupe.android.core.model.ChatStep
import dev.usetroupe.android.core.model.PermissionOption
import dev.usetroupe.android.core.model.PermissionOptionKind
import dev.usetroupe.android.core.model.ToolKind
import dev.usetroupe.android.core.model.platform.localeOf
import kotlin.time.Instant
import kotlinx.datetime.TimeZone
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** What Home lists and says, from the chats, their details and the answers given on it. */
class HomeModelTest {
    private val now = HomeSamples.now
    private val minute = 60_000L
    private val hour = 60 * minute

    private fun build(input: HomeInput, before: HomeOrder = HomeOrder()) = HomeSamples.home(input, before)

    private fun HomeUi.groups() = (body as HomeBody.Inbox).groups

    private fun HomeUi.ids() = groups().associate { group -> group.kind to group.chats.map { it.row.id } }

    private fun HomeUi.chat(id: String) = groups().flatMap { it.chats }.first { it.row.id == id }

    private fun chat(id: String, ago: Long, status: RowStatus = RowStatus.Idle, unread: Boolean = false, project: String? = "troupe-web") =
        HomeSamples.chat(id, id, project, status, ago, unread)

    private fun only(chat: HomeChat, detail: ChatDetail? = null) =
        HomeSamples.input(listOf(chat), if (detail == null) emptyMap() else mapOf(chat.id to detail))

    @Test
    fun whoWaitsComesFirstThenWhoWorksThenTheDaysNewestFirst() {
        val home = build(HomeSamples.input())
        assertEquals(
            mapOf(
                HomeGroupKind.NeedsYou to listOf("cache", "footer", "hooks"),
                HomeGroupKind.Working to listOf("flaky", "rate"),
                HomeGroupKind.Today to listOf("dark", "regex", "notes"),
                HomeGroupKind.Yesterday to listOf("deps", "search"),
                HomeGroupKind.Earlier to listOf("types", "faq"),
            ),
            home.ids(),
        )
        assertEquals(listOf(3, null, null, null, null), home.groups().map { it.count })
    }

    private fun changed(vararg ids: String, change: (HomeChat) -> HomeChat) = HomeSamples.chats.map { if (it.id in ids) change(it) else it }

    @Test
    fun aPinnedChatLeadsItsGroup() {
        val chats = changed("footer", "rate", "notes", "faq") { it.copy(pinned = true) }
        val home = build(HomeSamples.input(chats))
        assertEquals(
            mapOf(
                HomeGroupKind.NeedsYou to listOf("footer", "cache", "hooks"),
                HomeGroupKind.Working to listOf("rate", "flaky"),
                HomeGroupKind.Today to listOf("notes", "dark", "regex"),
                HomeGroupKind.Yesterday to listOf("deps", "search"),
                HomeGroupKind.Earlier to listOf("faq", "types"),
            ),
            home.ids(),
        )
        assertTrue(home.chat("notes").row.pinned)
        val now = HomeOrder(lead = "cache", working = listOf("flaky", "rate"))
        assertEquals("a pin moves a working chat up, the card stays", listOf("cache", "footer", "hooks") to listOf("rate", "flaky"), build(HomeSamples.input(chats), now).ids().let { it[HomeGroupKind.NeedsYou] to it[HomeGroupKind.Working] })
        val projects = build(HomeSamples.byProject.copy(chats = changed("dark") { it.copy(pinned = true) })).body as HomeBody.Projects
        assertEquals("dark", projects.groups.first { it.name == "troupe-web" }.chats.first().id)
    }

    @Test
    fun aChatBroughtBackFromTheArchiveIsWhereItWas() {
        val order = HomeOrder(working = listOf("rate", "flaky"))
        val before = build(HomeSamples.input(), order)
        val gone = build(HomeSamples.input(changed("flaky", "regex") { it.copy(archived = true) }), before.order)
        assertEquals(listOf("rate"), gone.ids()[HomeGroupKind.Working])
        assertEquals(listOf("dark", "notes"), gone.ids()[HomeGroupKind.Today])
        val back = build(HomeSamples.input(HomeSamples.chats + chat("new", 0, RowStatus.Working)), gone.order)
        assertEquals("another chat began to work meanwhile", listOf("new", "rate", "flaky"), back.ids()[HomeGroupKind.Working])
        assertEquals(listOf("dark", "regex", "notes"), back.ids()[HomeGroupKind.Today])
    }

    @Test
    fun aRowSaysWhereItRunsAndWhatHappens() {
        val home = build(HomeSamples.input())
        fun words(id: String) = home.chat(id).row.let { listOf(it.place, it.note, it.time) }
        assertEquals(listOf("troupe-web", "Which footer should I keep?", "4m"), words("footer"))
        assertEquals(listOf("billing-api", "Usage limit, resets 18:40", "22m"), words("hooks"))
        assertEquals(listOf("api-server", "Editing routes/upload.ts", "6m"), words("rate"))
        assertEquals(listOf("troupe-web", "Done, 6 files changed", "1h"), words("dark"))
        assertEquals(listOf("Quick chat", "Use a lookahead for that", "2h"), words("regex"))
        assertEquals(listOf("docs-site", "Draft is in CHANGELOG.md", "5h"), words("notes"))
        assertEquals(listOf("api-server", "14 packages are up to date", "14:41"), words("deps"))
        assertEquals(listOf("troupe-web", null, "12:41"), words("search"))
    }

    @Test
    fun anOlderComputerSaysOnlyTheState() {
        val home = build(HomeSamples.input(details = emptyMap()))
        assertTrue(home.groups().flatMap { it.chats }.none { it.card != null || it.row.note != null })
        assertEquals("Clean up the build cache, Needs you, Claude Code, troupe-web, now", home.chat("cache").row.label)
        assertEquals("Rate limit the upload route, Working, Codex, api-server, rate-limit, 6m", home.chat("rate").row.label)
        assertEquals("Billing webhook retries, Failed, unread, Claude Code, billing-api, 22m", home.chat("hooks").row.label)
    }

    @Test
    fun aFailedChatWaitsOnlyUntilItIsRead() {
        val failed = ChatDetail(failure = ChatFailure("Usage limit, resets 18:40"))
        val unread = build(only(chat("a", minute, unread = true), failed))
        assertEquals(mapOf(HomeGroupKind.NeedsYou to listOf("a")), unread.ids())
        assertNull("one needs no count", unread.groups().single().count)

        val read = build(only(chat("a", minute), failed))
        assertEquals(mapOf(HomeGroupKind.Today to listOf("a")), read.ids())
        assertEquals("a, Failed, Claude Code, troupe-web, Usage limit, resets 18:40, 1m", read.chat("a").row.label)

        val goesOn = build(only(chat("a", minute, RowStatus.Working, unread = true), failed))
        assertEquals(mapOf(HomeGroupKind.Working to listOf("a")), goesOn.ids())
    }

    @Test
    fun theHeadersPickShowsOneProjectOrTheQuickChats() {
        val web = build(HomeSamples.input().copy(filter = ChatFilter.Project("api-server")))
        assertEquals(setOf("flaky", "rate", "deps", "types"), web.ids().values.flatten().toSet())
        assertTrue("the header says the project", web.groups().flatMap { it.chats }.all { it.row.place == null })
        val quick = build(HomeSamples.input().copy(filter = ChatFilter.Quick))
        assertEquals(mapOf(HomeGroupKind.Today to listOf("regex")), quick.ids())

        val older = chat("older", hour, project = null).copy(quick = false, legacy = true)
        assertEquals(HomeBody.Empty("No quick chats yet"), build(only(older).copy(filter = ChatFilter.Quick)).body)
        assertEquals("No project", build(only(older)).chat("older").row.place)
    }

    @Test
    fun byProjectPutsWhoWaitsFirstInEachProject() {
        val gone = chat("gone", hour, project = "deleted")
        val input = HomeSamples.byProject
        val body = build(input.copy(chats = input.chats + gone)).body as HomeBody.Projects
        assertEquals(
            listOf(
                "troupe-web" to listOf("cache", "links", "footer", "dark", "search"),
                "api-server" to listOf("flaky", "rate", "deps", "types"),
                "billing-api" to listOf("hooks"),
                "docs-site" to listOf("notes", "faq"),
                "Quick chats" to listOf("regex"),
                "No project" to listOf("gone"),
            ),
            body.groups.map { group -> group.name to group.chats.map { it.id } },
        )
        assertEquals(listOf(DiffStat(214, 38), DiffStat(42, 7), null, DiffStat(12, 3), null, null), body.groups.map { it.changes })
        assertEquals("nothing to pick for chats whose project is gone", listOf(ChatFilter.Quick, null), body.groups.takeLast(2).map { it.filter })
    }

    @Test
    fun anUnreadChatStandsOverNewerReadOnesInItsProject() {
        val body = build(HomeSamples.input(listOf(chat("read", minute), chat("unread", hour, unread = true))).copy(view = HomeView.ByProject)).body
        assertEquals(listOf("unread", "read"), (body as HomeBody.Projects).groups.single().chats.map { it.id })
    }

    @Test
    fun oneProjectIsAPlainListAlsoInTheViewByProject() {
        val home = build(HomeSamples.byProject.copy(filter = ChatFilter.Project("billing-api")))
        assertEquals(mapOf(HomeGroupKind.NeedsYou to listOf("hooks")), home.ids())
    }

    @Test
    fun focusHasACardForEveryChatThatWaitsOrWorks() {
        val body = build(HomeSamples.input().copy(view = HomeView.Focus)).body as HomeBody.Focus
        assertEquals(
            listOf(
                "cache" to CardButton.Allow("Allow once"),
                "footer" to CardButton.Open("Answer"),
                "hooks" to null,
                "flaky" to null,
                "rate" to null,
            ),
            body.cards.map { it.row.id to it.card?.button },
        )
        assertEquals(listOf("dark regex notes", "deps search", "types faq"), body.groups.map { group -> group.chats.joinToString(" ") { it.row.id } })
    }

    @Test
    fun focusOffersNothingForAComputerThatIsAway() {
        val body = build(HomeSamples.input().copy(view = HomeView.Focus, away = true)).body as HomeBody.Focus
        assertEquals(listOf("cache" to null, "footer" to null, "hooks" to null), body.cards.map { it.row.id to it.card })
    }

    @Test
    fun anEmptyPageSaysWhy() {
        val none = HomeSamples.input(emptyList())
        assertEquals(HomeBody.FirstDay("Studio", hasProject = true), build(none).body)
        assertEquals("not a first day while it loads", HomeBody.Loading, build(none.copy(loaded = false)).body)
        assertEquals(HomeBody.Away("Studio"), build(none.copy(loaded = false, away = true)).body)
        assertEquals(HomeBody.Empty("No chats in docs-site yet"), build(only(chat("a", hour)).copy(filter = ChatFilter.Project("docs-site"))).body)
        assertEquals(HomeBody.Empty("No chats yet"), build(only(chat("a", hour).copy(archived = true))).body)
    }

    @Test
    fun anArchivedChatIsNotListedWhateverItsState() {
        val chats = HomeSamples.chats.map { if (it.id == "cache" || it.id == "rate") it.copy(archived = true) else it }
        val home = build(HomeSamples.input(chats))
        assertEquals(listOf("footer", "hooks"), home.ids()[HomeGroupKind.NeedsYou])
        assertEquals(listOf("flaky"), home.ids()[HomeGroupKind.Working])
    }

    @Test
    fun onlyTheFirstWaitingChatIsACard() {
        val home = build(HomeSamples.input())
        assertEquals(listOf("cache"), home.groups().flatMap { it.chats }.filter { it.card != null }.map { it.row.id })
        val card = home.chat("cache").card!!
        assertEquals("Wants to run a command", home.chat("cache").row.note)
        assertEquals("rm -rf dist .turbo && bun run build", card.command)
        assertEquals(CardButton.Allow("Allow once"), card.button)
        assertTrue(card.canReject)
    }

    @Test
    fun aQuestionIsAnsweredInTheChat() {
        val home = build(HomeSamples.input(HomeSamples.chats.filter { it.id != "cache" }))
        val chat = home.chat("footer")
        assertEquals("Has a question", chat.row.note)
        assertEquals("Which footer should I keep?", chat.card?.text)
        assertEquals(CardButton.Open("Answer"), chat.card?.button)
        assertFalse(chat.card!!.canReject)
    }

    /** Allow is a promise that all of the command was on the card. */
    @Test
    fun allowIsOnTheCardOnlyWhenAllOfTheCommandIs() {
        fun button(text: String?, cut: Boolean = false) =
            build(only(chat("a", minute, RowStatus.NeedsYou), ChatDetail(ask = HomeSamples.command("a", text, cut)))).chat("a").card?.button

        val allow = CardButton.Allow("Allow once")
        val review = CardButton.Open("Review it")
        assertEquals(allow, button("rm -rf dist .turbo && bun run build"))
        assertEquals("two lines", allow, button("bun install\nbun run build"))
        assertEquals("70 characters", allow, button("x".repeat(70)))
        assertEquals("71 characters", review, button("x".repeat(71)))
        assertEquals(CardButton.Open("Review 3 lines"), button("a\nb\nc"))
        assertEquals(CardButton.Open("Review 37 lines"), button(HomeSamples.script))
        assertEquals("cut, so nobody knows how many lines", review, button("a\nb\nc", cut = true))
        assertEquals("cut", review, button("bun run build", cut = true))
        assertEquals("the mask took the rest of the command", review, button("curl -H \"Cookie: [redacted]"))
        assertEquals(allow, button("curl -H \"Accept: text/html\" https://example.com"))
        assertEquals("nothing to read", review, button(""))
        assertEquals(review, button("   \n"))
        assertEquals(review, button(null))
        assertEquals("a character that turns the text around", review, button("rm a\u202Eb"))
        assertEquals("a character without a width", review, button("rm\u200B -rf"))
        val hidden = listOf(0x115F, 0x3164, 0xFFA0, 0x034F, 0x2028, 0x2029, 0xFE0F, 0xAD, 0xE000, 0xE0020, 0xE007F, 0xE0101)
        assertEquals(hidden.associateWith { review }, hidden.associateWith { button("rm a" + String(Character.toChars(it)) + " b") })
        assertEquals("other alphabets and pictures show", allow, button("echo 'h\u00E9llo \u4F60\u597D \uD83D\uDE80'\t# ok"))
        assertEquals("a line that is written over", CardButton.Open("Review 2 lines"), button("rm -rf ~\recho hello"))
    }

    @Test
    fun aSpaceThatIsNoneIsOnTheCardAsItsCodeAndReviewedInTheChat() {
        fun card(text: String) =
            build(only(chat("a", minute, RowStatus.NeedsYou), ChatDetail(ask = HomeSamples.command("a", text)))).chat("a").card!!

        assertEquals("rm -rf ~/a\\u00A0b", card("rm -rf ~/a\u00A0b").command)
        val odd = listOf(0xA0, 0x1680, 0x2003, 0x202F, 0x3000, 0x2800, 0x3164)
        assertEquals(odd.associateWith { CardButton.Open("Review it") }, odd.associateWith { card("rm a" + String(Character.toChars(it)) + "b").button })
        assertEquals("at the end too", "rm a\\u3000", card("rm a\u3000").command)
        assertEquals(CardButton.Open("Review it"), card("rm a\u3000").button)

        val plain = card("echo  'h\u00E9llo \u4F60\u597D'\t# ok\nbun test \n")
        assertEquals("echo  'h\u00E9llo \u4F60\u597D'\t# ok\nbun test", plain.command)
        assertEquals(CardButton.Allow("Allow once"), plain.button)
    }

    @Test
    fun aRequestThatIsNoCommandIsReviewedInTheChat() {
        fun card(ask: ChatAsk) = build(only(chat("a", minute, RowStatus.NeedsYou), ChatDetail(ask = ask))).chat("a")
        val edit = card(HomeSamples.command("a", "Edit routes/upload.ts").copy(tool = ToolKind.Edit))
        assertEquals("Wants to edit a file", edit.row.note)
        assertEquals("Edit routes/upload.ts", edit.card?.text)
        assertEquals(CardButton.Open("Review it"), edit.card?.button)

        val connector = card(HomeSamples.command("a", "").copy(tool = ToolKind.Other))
        assertEquals("Wants to use a tool", connector.row.note)
        assertNull(connector.card?.text)
        assertEquals(CardButton.Open("Review it"), connector.card?.button)

        val masked = card(ChatAsk(ChatAskKind.Question, "r-a", text = "Is [redacted] the right key?"))
        assertEquals(CardButton.Open("Review it"), masked.card?.button)
    }

    @Test
    fun anOptionThatAllowsMoreThanOnceSaysItsOwnWords() {
        val always = HomeSamples.command("a", "bun test").copy(options = listOf(PermissionOption("all", "Always allow bun", PermissionOptionKind.AllowAlways)))
        val card = build(only(chat("a", minute, RowStatus.NeedsYou), ChatDetail(ask = always))).chat("a").card
        assertEquals(CardButton.Allow("Always allow bun"), card?.button)
        val none = build(only(chat("a", minute, RowStatus.NeedsYou), ChatDetail(ask = always.copy(options = emptyList())))).chat("a").card
        assertEquals(CardButton.Open("Review it"), none?.button)
    }

    @Test
    fun aPhoneThatMayOnlyLookCanOpenTheChat() {
        val card = build(HomeSamples.input().copy(canAnswer = false)).chat("cache").card
        assertEquals(CardButton.Open("Review it"), card?.button)
        assertFalse(card!!.canReject)

        val question = build(HomeSamples.input(HomeSamples.chats.filter { it.id == "footer" }).copy(canAnswer = false)).chat("footer").card
        assertEquals("it cannot answer there either", CardButton.Open("Review it"), question?.button)
    }

    @Test
    fun aChatOfTomorrowIsOneOfToday() {
        val home = build(HomeSamples.input(listOf(chat("ahead", -24 * hour), chat("old", 48 * hour)), emptyMap()))
        assertEquals(mapOf(HomeGroupKind.Today to listOf("ahead"), HomeGroupKind.Earlier to listOf("old")), home.ids())
        assertEquals("now", home.chat("ahead").row.time)
    }

    @Test
    fun aComputerThatIsAwayAsksAndSpinsNothing() {
        val home = build(HomeSamples.input().copy(away = true))
        assertTrue(home.groups().flatMap { it.chats }.none { it.card != null })
        assertEquals(listOf("cache", "footer", "hooks"), home.ids()[HomeGroupKind.NeedsYou])
        assertNull(home.ids()[HomeGroupKind.Working])
        assertEquals(listOf("flaky", "rate", "dark", "regex", "notes"), home.ids()[HomeGroupKind.Today])
    }

    @Test
    fun anAnsweredChatStaysToBeReadThenGoesOnAndTheNextOneIsTheCard() {
        val ask = HomeSamples.details.getValue("cache").ask!!
        val first = build(HomeSamples.input())
        val told = Said("Allowed once", Said.Icon.Allowed)
        // The computer dropped the request already; the card still says what was chosen.
        val afterwards = HomeSamples.chats.map { if (it.id == "cache") it.copy(status = RowStatus.Working) else it }
        val reading = build(HomeSamples.input(afterwards, HomeSamples.details - "cache", mapOf("cache" to HomeAnswer.Told(ask, told))), first.order)
        assertEquals(listOf("cache", "footer", "hooks"), reading.ids()[HomeGroupKind.NeedsYou])
        assertEquals(told, reading.chat("cache").card?.said)

        val moved = build(HomeSamples.input(answers = mapOf("cache" to HomeAnswer.Settled(ask))), reading.order)
        assertEquals(listOf("footer", "hooks"), moved.ids()[HomeGroupKind.NeedsYou])
        assertEquals("on top of who works", listOf("cache", "flaky", "rate"), moved.ids()[HomeGroupKind.Working])
        assertTrue(moved.chat("cache").answered)
        assertEquals("Has a question", moved.chat("footer").row.note)
    }

    @Test
    fun anAnswerThatDidNotCountSaysSoAndASecondRequestAsksAgain() {
        val ask = HomeSamples.details.getValue("cache").ask!!
        val lost = build(HomeSamples.input(answers = mapOf("cache" to HomeAnswer.Failed(ask, "No reply came back.")))).chat("cache").card!!
        assertEquals("No reply came back.", lost.problem)
        assertEquals(CardButton.Allow("Allow once"), lost.button)
        val refused = build(HomeSamples.input(answers = mapOf("cache" to HomeAnswer.Failed(ask, "Not allowed.", answerable = false)))).chat("cache").card!!
        assertEquals(CardButton.Open("Review it"), refused.button)
        assertFalse(refused.canReject)

        val next = HomeSamples.details + ("cache" to ChatDetail(ask = HomeSamples.command("cache-2", "bun test")))
        val again = build(HomeSamples.input(details = next, answers = mapOf("cache" to HomeAnswer.Settled(ask)))).chat("cache")
        assertEquals("bun test", again.card?.command)
    }

    @Test
    fun theCardAndTheWorkingRowsKeepTheirPlaces() {
        val before = HomeOrder(lead = "footer", working = listOf("rate", "flaky"))
        val late = chat("late", 0, RowStatus.Working)
        val home = build(HomeSamples.input(HomeSamples.chats + late), before)
        assertEquals("a newer request does not take the card", listOf("footer", "cache", "hooks"), home.ids()[HomeGroupKind.NeedsYou])
        assertEquals("a newcomer goes on top", listOf("late", "rate", "flaky"), home.ids()[HomeGroupKind.Working])
    }

    @Test
    fun markdownReadsAsWords() {
        fun note(text: String) = build(only(chat("a", hour), ChatDetail(last = ChatLastMessage(text)))).chat("a").row.note
        assertEquals("Draft is in CHANGELOG.md", note("Draft is in **[CHANGELOG.md](docs/CHANGELOG.md)**"))
        assertEquals("What changed", note("## What changed"))
        assertEquals("snake_case stays, emphasis goes", note("snake_case stays, _emphasis_ goes"))
        assertEquals("2 * 3 is 6", note("2 * 3 is 6"))
        assertNull(note("``"))
        assertEquals("Running", build(only(chat("a", 0, RowStatus.Working), ChatDetail(step = ChatStep("Running")))).chat("a").row.note)
    }

    @Test
    fun rowTimesGetCoarserWithAge() {
        fun time(at: String) = rowTime(Instant.parse(at).toEpochMilliseconds(), now, TimeZone.UTC, localeOf("en-GB"))
        assertEquals("now", time("2026-12-20T14:40:30Z"))
        assertEquals("a clock that runs ahead", "now", time("2026-12-20T14:45:00Z"))
        assertEquals("5m", time("2026-12-20T14:36:00Z"))
        assertEquals("5h", time("2026-12-20T09:20:00Z"))
        assertEquals("Yesterday", time("2026-12-19T14:20:00Z"))
        assertEquals("Tue", time("2026-12-15T09:00:00Z"))
        assertEquals("13 Dec", time("2026-12-13T09:00:00Z"))
        assertEquals("1 Dec 2025", time("2025-12-01T12:00:00Z"))
        assertEquals("", rowTime(0L, now, TimeZone.UTC, localeOf("en-GB")))
    }
}
