package dev.usetroupe.android.core.data.workspace

import dev.usetroupe.android.core.net.ws.WorkspaceHttp
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.nullable
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/**
 * `POST /project/icon` with `{cwd}` over `http.invoke`, answering `IpcBody<Option<ProjectIcon>>`
 * (`src-tauri/src/web/project_icon_api.rs`, `src-tauri/src/project_icon/mod.rs`): the icon file of a
 * project, else the picture of its Git host, as a `data:` address. Null: draw its letter.
 */
class ProjectIconApi(http: WorkspaceHttp) {
    private val ipc = IpcClient(http)

    @Serializable
    private data class Found(val dataUri: String)

    suspend fun find(folder: String): WorkspaceResult<String?> =
        ipc.post("/project/icon", buildJsonObject { put("cwd", folder) }, Found.serializer().nullable) { it?.dataUri }
}
