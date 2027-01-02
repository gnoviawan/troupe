package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.testing.PlatformTest
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.StoreWatchState
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsWatchName
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

private const val FOUND = "data:image/svg+xml;base64,Zm91bmQ="
private const val PICKED = "data:image/png;base64,cGlja2Vk"

@OptIn(ExperimentalCoroutinesApi::class)
class ProjectIconsRepositoryTest : PlatformTest() {
    private val link = FakeHostLink()
    private val asked = mutableListOf<String>()
    private var answer: suspend (String) -> WorkspaceResult<String?> = { WorkspaceResult.Ok(FOUND) }
    private var now = 0L
    private val projects = MutableStateFlow(listing("web" to "/work/web"))

    private class Kept(val icons: MutableMap<String, ProjectIcon> = mutableMapOf()) : ProjectIconStore {
        override suspend fun load(hostId: String) = icons.toMap()

        override suspend fun save(hostId: String, projectId: String, icon: ProjectIcon?) {
            if (icon == null) icons.remove(projectId) else icons[projectId] = icon
        }
    }

    private fun listing(vararg folders: Pair<String, String?>, live: Boolean = true) =
        ProjectsState(projects = folders.map { (id, path) -> Project(ProjectId(id), id, "blue", path) }, loaded = true, live = live)

    private fun TestScope.icons(kept: ProjectIconStore? = null) = ProjectIconsRepository(link, projects, backgroundScope, "studio", kept, { now }) {
        asked += it
        answer(it)
    }

    private fun TestScope.show(icon: StateFlow<ProjectIcon?>) = backgroundScope.launch { icon.collect {} }.also { runCurrent() }

    private suspend fun TestScope.stored(project: String, uri: String?) {
        val value = uri?.let { Fixtures.json("""{"_version":1,"data":{"dataUri":"$it","mime":"image/png","source":"custom"}}""") }
        val state = if (value == null) StoreWatchState(exists = false) else StoreWatchState(exists = true, value = value)
        link.watchFlow(WsWatchName.Store, "shared/lww/project-icons/$project").emit(WatchUpdate.Store(state))
        runCurrent()
    }

    @Test
    fun `the picked icon goes before the one the computer finds and follows another device`() = runTest(UnconfinedTestDispatcher()) {
        val web = icons().of(ProjectId("web"))
        assertEquals(emptyList(), asked, "nobody looks yet")
        show(web)
        assertEquals(FOUND, web.value?.dataUri)

        stored("web", PICKED)
        assertEquals(PICKED, web.value?.dataUri)
        stored("web", "data:image/png;base64,b3RoZXI=")
        assertEquals("data:image/png;base64,b3RoZXI=", web.value?.dataUri)
        stored("web", "https://example.com/logo.png")
        assertEquals(FOUND, web.value?.dataUri, "an address is no picture")
        stored("web", PICKED)
        stored("web", null)
        assertEquals(FOUND, web.value?.dataUri)
        assertEquals(listOf("/work/web"), asked)
    }

    @Test
    fun `a project without any icon has none`() = runTest(UnconfinedTestDispatcher()) {
        projects.value = listing("web" to "/work/web", "notes" to null)
        answer = { WorkspaceResult.Ok(null) }
        val icons = icons()
        show(icons.of(ProjectId("web")))
        show(icons.of(ProjectId("notes")))
        assertNull(icons.of(ProjectId("web")).value)
        assertNull(icons.of(ProjectId("notes")).value)
        assertEquals(listOf("/work/web"), asked, "a project without a folder is not asked for")
    }

    @Test
    fun `rows and projects of one folder share one request which stands for a day`() = runTest(UnconfinedTestDispatcher()) {
        projects.value = listing("web" to "/work/web", "again" to "/work/web")
        val icons = icons()
        val rows = listOf(show(icons.of(ProjectId("web"))), show(icons.of(ProjectId("web"))), show(icons.of(ProjectId("again"))))
        assertEquals(FOUND, icons.of(ProjectId("again")).value?.dataUri)
        assertEquals(listOf("/work/web"), asked)

        rows.forEach { it.cancel() }
        advanceTimeBy(10_000)
        now = 23 * 3_600_000L
        val later = show(icons.of(ProjectId("web")))
        assertEquals(1, asked.size)

        later.cancel()
        advanceTimeBy(10_000)
        now = 25 * 3_600_000L
        show(icons.of(ProjectId("web")))
        assertEquals(2, asked.size)
    }

    @Test
    fun `four projects are asked for at a time`() = runTest(UnconfinedTestDispatcher()) {
        val names = (1..6).map { "p$it" }
        projects.value = listing(*names.map { it to "/work/$it" }.toTypedArray())
        val gates = names.associate { "/work/$it" to CompletableDeferred<Unit>() }
        answer = { gates.getValue(it).await(); WorkspaceResult.Ok(FOUND) }
        val icons = icons()
        names.forEach { show(icons.of(ProjectId(it))) }
        assertEquals(listOf("/work/p1", "/work/p2", "/work/p3", "/work/p4"), asked)

        gates.getValue("/work/p3").complete(Unit)
        runCurrent()
        assertEquals("/work/p5", asked.last())
        assertEquals(5, asked.size)
    }

    @Test
    fun `the kept icon is there before the computer answers and stays when it cannot`() = runTest(UnconfinedTestDispatcher()) {
        projects.value = listing("web" to "/work/web", live = false)
        val kept = Kept(mutableMapOf("web" to ProjectIcon("data:image/png;base64,a2VwdA==")))
        val web = icons(kept).of(ProjectId("web"))
        assertEquals("data:image/png;base64,a2VwdA==", web.value?.dataUri)
        show(web)
        assertEquals(emptyList(), asked, "the computer has not sent its projects yet")

        answer = { WorkspaceResult.Failed(WorkspaceCodes.UNREACHABLE, "offline") }
        projects.value = listing("web" to "/work/web")
        runCurrent()
        assertEquals("data:image/png;base64,a2VwdA==", web.value?.dataUri)

        answer = { WorkspaceResult.Ok(FOUND) }
        stored("web", null)
        assertEquals(FOUND, web.value?.dataUri, "asked again once the connection is back")
        assertEquals(ProjectIcon(FOUND), kept.icons["web"])

        stored("web", PICKED)
        assertEquals(ProjectIcon(PICKED, picked = true), kept.icons["web"])
    }

    @Test
    fun `an icon that is gone and a project that is gone leave the phone`() = runTest(UnconfinedTestDispatcher()) {
        val kept = Kept(mutableMapOf("web" to ProjectIcon(FOUND), "old" to ProjectIcon(FOUND)))
        projects.value = listing("web" to "/work/web", live = false)
        answer = { WorkspaceResult.Ok(null) }
        val web = icons(kept).of(ProjectId("web"))
        show(web)
        assertEquals(setOf("web", "old"), kept.icons.keys)

        projects.value = listing("web" to "/work/web")
        runCurrent()
        assertNull(web.value)
        assertEquals(emptySet(), kept.icons.keys)
    }

    @Test
    fun `a computer that could not say is asked again when the list opens later`() = runTest(UnconfinedTestDispatcher()) {
        answer = { WorkspaceResult.Failed("HTTP_INVOKE_TIMED_OUT", "the request did not finish within 190s") }
        val web = icons().of(ProjectId("web"))
        suspend fun openAt(ms: Long) {
            now = ms
            val list = show(web)
            list.cancel()
            advanceTimeBy(10_000)
        }
        openAt(0)
        assertNull(web.value)
        openAt(30_000)
        assertEquals(1, asked.size, "not each time")

        answer = { WorkspaceResult.Failed("HTTP_502", "bad gateway") }
        openAt(61_000)
        assertEquals(2, asked.size)
        answer = { WorkspaceResult.Ok(FOUND) }
        openAt(122_000)
        assertEquals(FOUND, web.value?.dataUri)
        openAt(200_000)
        assertEquals(3, asked.size, "an answer stands")
    }

    @Test
    fun `an icon that is too long is none and is not kept`() = runTest(UnconfinedTestDispatcher()) {
        val long = "data:image/png;base64," + "A".repeat(400_000)
        val kept = Kept()
        answer = { WorkspaceResult.Ok(long) }
        val web = icons(kept).of(ProjectId("web"))
        show(web)
        stored("web", long)
        assertNull(web.value)
        assertEquals(emptyMap(), kept.icons)
    }

    @Test
    fun `a request that fails after its reader left is not the answer for the next one`() = runTest(UnconfinedTestDispatcher()) {
        val gate = CompletableDeferred<Unit>()
        answer = { gate.await(); WorkspaceResult.Failed(WorkspaceCodes.UNREACHABLE, "offline") }
        val web = icons().of(ProjectId("web"))
        show(web)
        stored("web", PICKED)
        gate.complete(Unit)
        runCurrent()
        assertEquals(1, asked.size)

        answer = { WorkspaceResult.Ok(FOUND) }
        stored("web", null)
        assertEquals(FOUND, web.value?.dataUri)
    }

    @Test
    fun `the pick of a project that is gone does not come back to the phone`() = runTest(UnconfinedTestDispatcher()) {
        projects.value = listing("web" to "/work/web", "docs" to "/work/docs")
        val kept = Kept()
        val web = icons(kept).of(ProjectId("web"))
        show(web)
        stored("web", PICKED)
        assertEquals(setOf("web"), kept.icons.keys)

        projects.value = listing("docs" to "/work/docs")
        runCurrent()
        stored("web", PICKED)
        assertEquals(emptySet(), kept.icons.keys)
        assertNull(web.value)
    }

    @Test
    fun `a project without a folder keeps its pick`() = runTest(UnconfinedTestDispatcher()) {
        projects.value = listing("notes" to null)
        val kept = Kept()
        val notes = icons(kept).of(ProjectId("notes"))
        show(notes)
        stored("notes", PICKED)
        assertEquals(PICKED, notes.value?.dataUri)
        assertEquals(setOf("notes"), kept.icons.keys)
    }

    @Test
    fun `an older computer is asked once and its projects keep their letter`() = runTest(UnconfinedTestDispatcher()) {
        answer = { WorkspaceResult.Failed("not_implemented", "http 404") }
        val web = icons().of(ProjectId("web"))
        show(web)
        stored("web", null)
        stored("web", null)
        assertNull(web.value)
        assertEquals(1, asked.size)
    }
}
