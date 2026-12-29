package dev.usetroupe.android.session

import android.content.Context
import dev.usetroupe.android.core.data.domain.ProjectIcon
import dev.usetroupe.android.core.data.domain.ProjectIconStore
import dev.usetroupe.android.core.model.TroupeJson
import java.io.File
import java.io.IOException
import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.builtins.MapSerializer
import kotlinx.serialization.builtins.serializer

/** [ProjectIconStore] as a folder for each computer in [folder], with a file for each project that has an icon. */
class ProjectIconFiles(private val folder: File, private val io: CoroutineContext = Dispatchers.IO) : ProjectIconStore {
    /** The one project of a file, by its id. */
    private val kept = MapSerializer(String.serializer(), ProjectIcon.serializer())

    private val lock = Mutex()

    /** The folders of the computers this phone has, null until [keepOnly] said so. */
    private var folders: Set<String>? = null

    override suspend fun load(hostId: String): Map<String, ProjectIcon> = withContext(io) {
        of(hostId).listFiles().orEmpty().filter { it.extension == JSON }.flatMap { read(it).entries }.associate { it.toPair() }
    }

    override suspend fun save(hostId: String, projectId: String, icon: ProjectIcon?) = withContext(io) { lock.withLock { write(hostId, projectId, icon) } }

    private fun write(hostId: String, projectId: String, icon: ProjectIcon?) {
        // An answer can still come in for a computer that was just removed.
        if (folders?.contains(fileNameOf(hostId)) == false) return
        val file = File(of(hostId), "${fileNameOf(projectId)}.$JSON")
        try {
            if (icon == null) {
                file.delete()
            } else {
                file.parentFile?.mkdirs()
                // Whole or not at all: the app can be killed while it writes.
                val next = File(file.path + ".new")
                next.writeText(TroupeJson.encodeToString(kept, mapOf(projectId to icon)))
                next.renameTo(file)
            }
        } catch (_: IOException) {
            // It is asked for again.
        }
    }

    /** Forgets the computers that were removed from this phone. */
    suspend fun keepOnly(hostIds: Collection<String>) = withContext(io) {
        val names = hostIds.mapTo(HashSet(), ::fileNameOf)
        lock.withLock {
            folders = names
            folder.listFiles().orEmpty().filterNot { it.name in names }.forEach { it.deleteRecursively() }
        }
    }

    private fun read(file: File): Map<String, ProjectIcon> = try {
        TroupeJson.decodeFromString(kept, file.readText())
    } catch (_: IOException) {
        emptyMap()
    } catch (_: IllegalArgumentException) {
        // Not JSON, or a map that breaks off in its middle, which is no SerializationException.
        emptyMap()
    }

    private fun of(hostId: String) = File(folder, fileNameOf(hostId))

    companion object {
        private const val JSON = "json"

        /** Out of the phone's backup, like the kept lists. */
        fun create(context: Context): ProjectIconFiles = ProjectIconFiles(File(context.noBackupFilesDir, "project_icons"))
    }
}
