package dev.usetroupe.android.session

import android.content.Context
import dev.usetroupe.android.core.data.domain.ProjectIcon
import dev.usetroupe.android.core.data.domain.ProjectIconStore
import dev.usetroupe.android.core.model.TroupeJson
import java.io.File
import java.io.IOException
import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException

/** [ProjectIconStore] as a folder for each computer in [folder], with a file for each project that has an icon. */
class ProjectIconFiles(private val folder: File, private val io: CoroutineContext = Dispatchers.IO) : ProjectIconStore {
    @Serializable
    private class Kept(val project: String, val icon: ProjectIcon)

    override suspend fun load(hostId: String): Map<String, ProjectIcon> = withContext(io) {
        of(hostId).listFiles().orEmpty().filter { it.extension == JSON }.mapNotNull(::read).associate { it.project to it.icon }
    }

    override suspend fun save(hostId: String, projectId: String, icon: ProjectIcon?) = withContext<Unit>(io) {
        val file = File(of(hostId), "${fileNameOf(projectId)}.$JSON")
        try {
            if (icon == null) {
                file.delete()
            } else {
                file.parentFile?.mkdirs()
                // Whole or not at all: the app can be killed while it writes.
                val next = File(file.path + ".new")
                next.writeText(TroupeJson.encodeToString(Kept.serializer(), Kept(projectId, icon)))
                next.renameTo(file)
            }
        } catch (_: IOException) {
            // It is asked for again.
        }
    }

    /** Forgets the computers that were removed from this phone. */
    suspend fun keepOnly(hostIds: Collection<String>) = withContext<Unit>(io) {
        val kept = hostIds.mapTo(HashSet(), ::fileNameOf)
        folder.listFiles().orEmpty().filterNot { it.name in kept }.forEach { it.deleteRecursively() }
    }

    private fun read(file: File): Kept? = try {
        TroupeJson.decodeFromString(Kept.serializer(), file.readText())
    } catch (_: IOException) {
        null
    } catch (_: SerializationException) {
        null
    }

    private fun of(hostId: String) = File(folder, fileNameOf(hostId))

    companion object {
        private const val JSON = "json"

        /** Out of the phone's backup, like the kept lists. */
        fun create(context: Context): ProjectIconFiles = ProjectIconFiles(File(context.noBackupFilesDir, "project_icons"))
    }
}
