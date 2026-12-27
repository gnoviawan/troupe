package dev.usetroupe.android.core.data.workspace

import dev.usetroupe.android.core.model.HttpInvokeReply
import dev.usetroupe.android.core.model.HttpInvokeRequest
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WorkspaceHttp
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.Json
import kotlin.io.encoding.Base64
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertIs

/** The `/worktree/` routes as `src-tauri/src/web/worktree_api.rs` serves them. */
class WorktreeApiTest {
    private val replies = mutableMapOf<String, ArrayDeque<WsResult<HttpInvokeReply>>>()
    private val sent = mutableListOf<HttpInvokeRequest>()
    private val ids = ArrayDeque(listOf("id-1", "beef0000-id-2", "id-3"))
    private val api = WorktreeApi(
        WorkspaceHttp {
            sent += it
            val waiting = replies[it.path.substringBefore('?')] ?: return@WorkspaceHttp WsResult.Failed(RequestFailure.NotConnected)
            if (waiting.size > 1) waiting.removeFirst() else waiting.first()
        },
        idFactory = { ids.removeFirst() },
    )

    private fun ok(body: String): WsResult<HttpInvokeReply> = WsResult.Ok(HttpInvokeReply(200, emptyMap(), Base64.encode(body.encodeToByteArray())))

    private fun on(route: String, vararg bodies: String) {
        replies[route] = ArrayDeque(bodies.map(::ok))
    }

    private fun bodyOf(request: HttpInvokeRequest) = Json.parseToJsonElement(Base64.decode(request.bodyB64!!).decodeToString())

    private fun json(text: String) = Json.parseToJsonElement(text)

    private val made = """{"success":true,"data":{"name":"1a2b3c4d","branch":"chat/1a2b3c4d","path":"/src/web/.termul/worktrees/1a2b3c4d","headCommit":"abc"}}"""

    @Test
    fun `a project lists its local branches and the worktrees next to its folder`() = runTest {
        on("/worktree/resolve-base-branch", """{"success":true,"data":{"defaultBase":"main","currentBranch":"dev","isDetached":false}}""")
        on(
            "/worktree/branches",
            """{"success":true,"data":[{"name":"main","isRemote":false,"isCurrent":false,"upstream":null,"hasOtherWorktree":false},{"name":"dev","isRemote":false,"isCurrent":true,"upstream":null,"hasOtherWorktree":false},{"name":"origin/main","isRemote":true,"isCurrent":false,"upstream":null,"hasOtherWorktree":false}]}""",
        )
        on(
            "/worktree/list",
            """{"success":true,"data":[{"name":"web","branch":"dev","path":"/src/web/","headCommit":"a"},{"name":"rate-limit","branch":"feat/rate-limit","path":"/src/web/.termul/worktrees/rate-limit","headCommit":"b"},{"name":"old","branch":"old","path":"/other/old","headCommit":"c","outsideProjectRoot":true}]}""",
        )

        assertEquals(
            WorkspaceResult.Ok(
                ProjectWorktrees(
                    currentBranch = "dev",
                    defaultBase = "main",
                    bases = listOf("dev", "main"),
                    worktrees = listOf(
                        Worktree("rate-limit", "feat/rate-limit", "/src/web/.termul/worktrees/rate-limit"),
                        Worktree("old", "old", "/other/old", outside = true),
                    ),
                ),
            ),
            api.load("/src/web"),
        )
        assertEquals(
            setOf("GET /worktree/branches?projectPath=%2Fsrc%2Fweb", "POST /worktree/list", "POST /worktree/resolve-base-branch"),
            sent.map { "${it.method} ${it.path}" }.toSet(),
        )
        sent.filter { it.method == "POST" }.forEach { assertEquals(json("""{"projectPath":"/src/web"}"""), bodyOf(it)) }
    }

    @Test
    fun `a folder that is no repository says so`() = runTest {
        val refused = """{"success":false,"error":"Not a git repository.","code":"NOT_A_GIT_REPO"}"""
        listOf("/worktree/resolve-base-branch", "/worktree/branches", "/worktree/list").forEach { on(it, refused) }
        assertEquals(WorkspaceResult.Failed("NOT_A_GIT_REPO", "Not a git repository."), api.load("/src/notes"))
    }

    @Test
    fun `a new worktree is made as the desktop makes it and its include files follow`() = runTest {
        on("/worktree/create", made)
        on("/worktree/copy-include-files", """{"success":false,"error":"disk full","code":"WORKTREE_CREATE_FAILED"}""")

        val result = api.create("/src/web", "chat/1a2b3c4d", "main")

        assertEquals(WorkspaceResult.Ok(Worktree("1a2b3c4d", "chat/1a2b3c4d", "/src/web/.termul/worktrees/1a2b3c4d")), result)
        val (create, copy) = sent
        assertEquals("POST /worktree/create", "${create.method} ${create.path}")
        assertEquals("id-1", create.headers["x-command-id"])
        assertEquals(json("""{"projectPath":"/src/web","name":"1a2b3c4d","branch":"chat/1a2b3c4d","isNewBranch":true,"startRef":"main"}"""), bodyOf(create))
        assertEquals("POST /worktree/copy-include-files", "${copy.method} ${copy.path}")
        assertEquals(json("""{"projectPath":"/src/web","worktreePath":"/src/web/.termul/worktrees/1a2b3c4d"}"""), bodyOf(copy))
    }

    @Test
    fun `a taken name gets one more try`() = runTest {
        val taken = """{"success":false,"error":"Branch already exists.","code":"BRANCH_EXISTS"}"""
        on("/worktree/create", taken, made)
        api.create("/src/web", "chat/1a2b3c4d", "main")
        assertEquals(json("""{"projectPath":"/src/web","name":"1a2b3c4d-2","branch":"chat/1a2b3c4d-2","isNewBranch":true,"startRef":"main"}"""), bodyOf(sent[1]))

        sent.clear()
        on("/worktree/create", taken)
        assertEquals(WorkspaceResult.Failed("BRANCH_EXISTS", "Branch already exists."), api.create("/src/web", "fix-login", "dev", "beef0000"))
        assertEquals(
            listOf("fix-login", "fix-login-beef"),
            sent.map { bodyOf(it).toString().substringAfter("\"branch\":\"").substringBefore('"') },
        )
    }

    @Test
    fun `a lost answer is asked for again under the same id`() = runTest {
        replies["/worktree/create"] = ArrayDeque(
            listOf(
                WsResult.Failed(RequestFailure.Closed),
                ok("""{"success":false,"error":"still running","code":"IN_PROGRESS","receipt":"in_progress"}"""),
                ok(made),
            ),
        )
        api.create("/src/web", "chat/1a2b3c4d", "main")
        assertEquals(listOf("id-1", "id-1", "id-1"), sent.take(3).map { it.headers["x-command-id"] })
    }

    @Test
    fun `a lost answer to the second name is asked for again under the same name and id`() = runTest {
        val taken = ok("""{"success":false,"error":"Branch already exists.","code":"BRANCH_EXISTS"}""")
        val lost = WsResult.Failed(RequestFailure.Closed)
        replies["/worktree/create"] = ArrayDeque(listOf(taken, lost, lost, lost, taken, ok(made)))
        assertEquals("UNREACHABLE", (api.create("/src/web", "fix-login", "main", "beef0000") as WorkspaceResult.Failed).code)
        assertIs<WorkspaceResult.Ok<Worktree>>(api.create("/src/web", "fix-login", "main", "beef0000"))

        val creates = sent.filter { it.path == "/worktree/create" }.map { it.headers["x-command-id"] to bodyOf(it) }
        assertEquals(6, creates.size)
        assertEquals(2, creates.distinct().size)
        assertEquals("beef0000-2", creates.last().first)
    }

    @Test
    fun `include files are asked for once more after a drop`() = runTest {
        on("/worktree/create", made)
        replies["/worktree/copy-include-files"] = ArrayDeque(listOf(WsResult.Failed(RequestFailure.Closed), ok("""{"success":true,"data":{"copied":1}}""")))
        api.create("/src/web", "chat/1a2b3c4d", "main")
        assertEquals(listOf("/worktree/create", "/worktree/copy-include-files", "/worktree/copy-include-files"), sent.map { it.path })
    }

    @Test
    fun `a typed name becomes a branch name`() {
        assertEquals("Fix-the-login", WorktreeApi.branchName(" Fix the  login! "))
        assertEquals("feat/login_v1.2", WorktreeApi.branchName("feat/login_v1.2"))
        assertEquals("", WorktreeApi.branchName("  ?? "))
        assertEquals("chat/1a2b3c4d", WorktreeApi.proposedBranch("1a2b3c4d-0000-4000-8000-000000000000"))
    }
}
