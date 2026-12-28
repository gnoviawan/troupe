package dev.usetroupe.android.core.data.workspace

import dev.usetroupe.android.core.model.HttpInvokeReply
import dev.usetroupe.android.core.model.HttpInvokeRequest
import dev.usetroupe.android.core.model.WsError
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WorkspaceHttp
import dev.usetroupe.android.core.net.ws.WsResult
import kotlin.io.encoding.Base64
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/**
 * The files, search and git routes as the host answers them over `http.invoke`. Reply bodies are
 * the host's `IpcBody` shapes (`src-tauri/src/web/fs_api.rs:45-151`, `git_api.rs`,
 * `trackers/git_tracker/types.rs`, `commit_detail.rs`, `search_api.rs`).
 */
class HttpWorkspaceApiTest {
    private class Host {
        val sent = mutableListOf<HttpInvokeRequest>()
        val replies = ArrayDeque<WsResult<HttpInvokeReply>>()

        fun answer(body: String, status: Int = 200) {
            replies.addLast(WsResult.Ok(HttpInvokeReply(status, mapOf("content-type" to "application/json"), Base64.encode(body.encodeToByteArray()))))
        }

        fun lose(failure: RequestFailure) {
            replies.addLast(WsResult.Failed(failure))
        }

        val http = WorkspaceHttp { request ->
            sent += request
            replies.removeFirst()
        }

        fun body(index: Int = sent.lastIndex): JsonObject =
            Json.parseToJsonElement(Base64.decode(sent[index].bodyB64!!).decodeToString()).jsonObject
    }

    private val host = Host()
    private val api = HttpWorkspaceApi(host.http, idFactory = { "cmd-1" })

    @Test
    fun listReadsDirectoryEntriesFromTheEncodedPath() = runTest {
        host.answer(
            """{"success":true,"data":[
              {"name":"src","path":"/w/app/src","type":"directory","extension":null,"size":0,"modifiedAt":1},
              {"name":"node_modules","path":"/w/app/node_modules","type":"directory","extension":null,"size":0,"modifiedAt":2,"ignored":true},
              {"name":"README.md","path":"/w/app/README.md","type":"file","extension":".md","size":12,"modifiedAt":3}
            ]}""",
        )

        val result = api.list("/w/app dir")

        assertEquals("GET", host.sent.single().method)
        assertEquals("/fs/ls?path=%2Fw%2Fapp%20dir", host.sent.single().path)
        val entries = (result as WorkspaceResult.Ok).value
        assertEquals(listOf("src", "node_modules", "README.md"), entries.map { it.name })
        assertTrue(entries[0].isDirectory && !entries[0].ignored)
        assertTrue(entries[1].ignored)
        assertEquals(12, entries[2].size)
    }

    @Test
    fun readKeepsTheContentHashAndNamesBinaryAndLargeFiles() = runTest {
        host.answer("""{"success":true,"data":{"content":"# Hi","encoding":"utf-8","size":4,"modifiedAt":9,"contentHash":"ab12"}}""")
        assertEquals(FileText("# Hi", 4, 9, "ab12"), (api.read("/w/README.md") as WorkspaceResult.Ok).value)

        host.answer("""{"success":false,"error":"binary","code":"BINARY_FILE"}""")
        assertEquals(WorkspaceCodes.BINARY_FILE, (api.read("/w/logo.png") as WorkspaceResult.Failed).code)
    }

    @Test
    fun saveSendsTheHashItReadWithAndACommandId() = runTest {
        host.answer("""{"success":true,"data":null}""")

        val result = api.write("/w/a.ts", "x", WritePrecondition.Matches("ab12"))

        assertEquals(WorkspaceResult.Ok(Unit), result)
        val request = host.sent.single()
        assertEquals("/fs/write", request.path)
        assertEquals("cmd-1", request.headers["x-command-id"])
        assertEquals("application/json", request.headers["content-type"])
        assertEquals("ab12", host.body()["expected"]!!.jsonObject["sha256"]!!.jsonPrimitive.content)
    }

    @Test
    fun aNewFileMayNotReplaceOne() = runTest {
        host.answer("""{"success":true,"data":null}""")
        api.write("/w/new.ts", "", WritePrecondition.Absent)
        assertEquals("absent", host.body()["expected"]!!.jsonPrimitive.content)
    }

    @Test
    fun aStaleHashIsAConflict() = runTest {
        host.answer("""{"success":false,"error":"the file changed since it was read; nothing was written","code":"PRECONDITION_FAILED"}""")

        val failed = api.write("/w/a.ts", "x", WritePrecondition.Matches("old")) as WorkspaceResult.Failed

        assertEquals(WorkspaceCodes.PRECONDITION_FAILED, failed.code)
    }

    @Test
    fun aLostWriteAnswerIsResentWithTheSameCommandId() = runTest {
        host.lose(RequestFailure.Closed)
        host.answer("""{"success":true,"receipt":"in_progress"}""")
        host.answer("""{"success":true,"data":null}""")

        val result = api.write("/w/a.ts", "x", WritePrecondition.None)

        assertEquals(WorkspaceResult.Ok(Unit), result)
        assertEquals(3, host.sent.size)
        assertEquals(setOf("cmd-1"), host.sent.map { it.headers["x-command-id"] }.toSet())
        assertNull(host.body()["expected"])
    }

    @Test
    fun noConnectionIsNotRetried() = runTest {
        host.lose(RequestFailure.NotConnected)
        assertEquals(WorkspaceCodes.UNREACHABLE, (api.commit("/w", "s", "") as WorkspaceResult.Failed).code)
        assertEquals(1, host.sent.size)
    }

    @Test
    fun aViewOnlyDeviceReadsAsReadOnly() = runTest {
        host.answer("""{"success":false,"code":"READ_ONLY","error":"Read only"}""", status = 403)
        assertTrue((api.stage("/w", "a.ts") as WorkspaceResult.Failed).isReadOnly())
    }

    @Test
    fun aBridgeRefusalKeepsItsCode() = runTest {
        host.replies.addLast(WsResult.Err(WsError(WsErrorCode("HTTP_INVOKE_TOO_LARGE"), "too large")))
        assertEquals("HTTP_INVOKE_TOO_LARGE", (api.read("/w/big") as WorkspaceResult.Failed).code)
    }

    @Test
    fun plainTextRejectionsAreFailuresNotCrashes() = runTest {
        host.answer("Failed to deserialize the JSON body", status = 422)
        assertEquals("HTTP_422", (api.mkdir("/w/x") as WorkspaceResult.Failed).code)
    }

    @Test
    fun gitStatusSplitsStagedAndUnstagedEntries() = runTest {
        host.answer(
            """{"success":true,"data":[
              {"path":"src/a.ts","status":"modified","staged":true},
              {"path":"src/a.ts","status":"modified","staged":false},
              {"path":"notes.md","status":"untracked","staged":false},
              {"path":"old.ts","status":"deleted","staged":true}
            ]}""",
        )

        val entries = (api.status("/w") as WorkspaceResult.Ok).value

        assertEquals("/git/status", host.sent.single().path)
        assertEquals("/w", host.body()["cwd"]!!.jsonPrimitive.content)
        assertEquals(
            listOf(
                GitStatusEntry("src/a.ts", GitFileStatus.Modified, staged = true),
                GitStatusEntry("src/a.ts", GitFileStatus.Modified, staged = false),
                GitStatusEntry("notes.md", GitFileStatus.Untracked, staged = false),
                GitStatusEntry("old.ts", GitFileStatus.Deleted, staged = true),
            ),
            entries,
        )
    }

    @Test
    fun commitContextAndDiffStatRead() = runTest {
        host.answer(
            """{"success":true,"data":{"branch":"main","hasUpstream":true,"ahead":2,"behind":0,"stagedCount":1,"hasHead":true,"lastSubject":"x","lastBody":""}}""",
        )
        assertEquals(GitCommitContext("main", true, 2, 0, 1, true), (api.commitContext("/w") as WorkspaceResult.Ok).value)

        host.answer("""{"success":true,"data":{"added":18,"removed":4,"files":[{"path":"src/a.ts","added":18,"removed":4}],"root":"/w"}}""")
        val stat = (api.diffStat("/w") as WorkspaceResult.Ok).value
        assertEquals(LineCounts(18, 4), stat.files["src/a.ts"])
    }

    @Test
    fun commitIsLedgered() = runTest {
        host.answer("""{"success":true,"data":null}""")

        api.commit("/w", "Add a toggle", "")

        assertEquals("cmd-1", host.sent.single().headers["x-command-id"])
        assertEquals("Add a toggle", host.body()["summary"]!!.jsonPrimitive.content)
        assertEquals(null, host.body()["expectedHead"])
    }

    @Test
    fun commitSaysWhichHeadItWasWrittenFor() = runTest {
        host.answer("""{"success":true,"data":null}""")

        api.commit("/w", "Add a toggle", "Follows the system.", expectedHead = "")

        assertEquals("", host.body()["expectedHead"]!!.jsonPrimitive.content)
        assertEquals("Follows the system.", host.body()["description"]!!.jsonPrimitive.content)
    }

    @Test
    fun aComputerThatDoesNotKnowTheRequestIsOlder() {
        assertEquals(true, WorkspaceResult.Failed("not_implemented", "unknown request type").isTooOld())
        assertEquals(true, WorkspaceResult.Failed("HTTP_INVOKE_ROUTE_REFUSED", "not bridged").isTooOld())
        assertEquals(false, WorkspaceResult.Failed("GIT_ERROR", "fatal: not a git repository").isTooOld())
    }

    @Test
    fun logAndCommitDetailRead() = runTest {
        host.answer(
            """{"success":true,"data":[{"hash":"e7d2b10aaaa","shortHash":"e7d2b10","parents":["4b19c03bbbb"],
              "refs":["HEAD -> refs/heads/main"],"author":"GN","date":"2026-12-20T09:00:00+07:00","subject":"Write the notes"}]}""",
        )
        val commits = (api.log("/w", 200, allBranches = false) as WorkspaceResult.Ok).value
        assertEquals("Write the notes", commits.single().subject)
        assertEquals(false, host.body()["all"]!!.jsonPrimitive.content.toBoolean())

        host.answer(
            """{"success":true,"data":{"hash":"e7d2b10aaaa","authorEmail":"gn@example.com","message":"Write the notes\n\nBody",
              "parents":["4b19c03bbbb"],"files":[{"path":"bin.png","oldPath":null,"status":"A","added":null,"removed":null},
              {"path":"CHANGELOG.md","oldPath":null,"status":"M","added":3,"removed":1}],"filesTruncated":false}}""",
        )
        val detail = (api.commitDetail("/w", "e7d2b10aaaa") as WorkspaceResult.Ok).value
        assertEquals(listOf(null, 3), detail.files.map { it.added })
    }

    @Test
    fun searchReadsNamesAndText() = runTest {
        host.answer("""{"success":true,"data":{"files":[{"path":"src/useDarkMode.ts","ignored":false},{"path":"src","ignored":false,"kind":"dir"}],"truncated":false}}""")
        val names = (api.findFiles("/w", "dark") as WorkspaceResult.Ok).value
        assertEquals("/search/file-names?root=%2Fw&query=dark", host.sent.last().path)
        assertEquals(listOf(false, true), names.hits.map { it.isDirectory })

        host.answer(
            """{"success":true,"data":{"results":[{"filePath":"/w/src/a.ts","matches":[{"lineNumber":2,"lineText":"import x"}]}],
              "truncated":false,"scannedFiles":0,"failedFiles":0}}""",
        )
        val text = (api.searchText("/w", "import") as WorkspaceResult.Ok).value
        assertEquals(TextMatch(2, "import x"), text.files.single().matches.single())
    }
}
