package dev.usetroupe.android.core.data.workspace

import dev.usetroupe.android.core.model.HttpInvokeReply
import dev.usetroupe.android.core.model.HttpInvokeRequest
import dev.usetroupe.android.core.net.ws.WorkspaceHttp
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.coroutines.test.runTest
import kotlin.io.encoding.Base64
import kotlin.test.Test
import kotlin.test.assertEquals

/** `/project/icon` as `src-tauri/src/web/project_icon_api.rs` serves it. */
class ProjectIconApiTest {
    private val sent = mutableListOf<HttpInvokeRequest>()
    private var body = ""
    private val api = ProjectIconApi(
        WorkspaceHttp {
            sent += it
            WsResult.Ok(HttpInvokeReply(200, emptyMap(), Base64.encode(body.encodeToByteArray())))
        },
    )

    @Test
    fun `the folder goes out and the icon comes back`() = runTest {
        body = """{"success":true,"data":{"dataUri":"data:image/png;base64,aWNvbg==","mime":"image/png","source":"local:public/favicon.png"}}"""
        assertEquals(WorkspaceResult.Ok("data:image/png;base64,aWNvbg=="), api.find("/work/web"))
        val request = sent.single()
        assertEquals("POST", request.method)
        assertEquals("/project/icon", request.path)
        assertEquals("""{"cwd":"/work/web"}""", Base64.decode(request.bodyB64!!).decodeToString())
    }

    @Test
    fun `a project without an icon has null`() = runTest {
        body = """{"success":true,"data":null}"""
        assertEquals(WorkspaceResult.Ok(null), api.find("/work/web"))
    }
}
