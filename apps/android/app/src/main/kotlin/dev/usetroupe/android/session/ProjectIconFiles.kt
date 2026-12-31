package dev.usetroupe.android.session

import dev.usetroupe.android.core.data.domain.ProjectIcon
import dev.usetroupe.android.core.data.domain.ProjectIconStore
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.platform.children
import dev.usetroupe.android.platform.disk
import dev.usetroupe.android.platform.ioDispatcher
import dev.usetroupe.android.platform.readText
import dev.usetroupe.android.platform.remove
import dev.usetroupe.android.platform.replaceText
import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.builtins.MapSerializer
import kotlinx.serialization.builtins.serializer
import okio.IOException
import okio.Path

/** [ProjectIconStore] as a folder for each computer in [folder], with a file for each project that has an icon. */
class ProjectIconFiles(private val folder: Path, private val io: CoroutineContext = ioDispatcher) : ProjectIconStore {
    /** The one project of a file, by its id. */
    private val kept = MapSerializer(String.serializer(), ProjectIcon.serializer())

    private val lock = Mutex()

    /** The folders of the computers this phone has, null until [keepOnly] said so. */
    private var folders: Set<String>? = null

    override suspend fun load(hostId: String): Map<String, ProjectIcon> = withContext(io) {
        of(hostId).children().filter { it.name.endsWith(JSON) }.flatMap { read(it).entries }.associate { it.toPair() }
    }

    override suspend fun save(hostId: String, projectId: String, icon: ProjectIcon?) = withContext(io) { lock.withLock { write(hostId, projectId, icon) } }

    private fun write(hostId: String, projectId: String, icon: ProjectIcon?) {
        // An answer can still come in for a computer that was just removed.
        if (folders?.contains(fileNameOf(hostId)) == false) return
        val file = of(hostId) / "${fileNameOf(projectId)}$JSON"
        try {
            if (icon == null) {
                file.remove()
            } else {
                disk.createDirectories(of(hostId))
                file.replaceText(TroupeJson.encodeToString(kept, mapOf(projectId to icon)))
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
            folder.children().filterNot { it.name in names }.forEach(Path::remove)
        }
    }

    private fun read(file: Path): Map<String, ProjectIcon> = try {
        TroupeJson.decodeFromString(kept, file.readText())
    } catch (_: IOException) {
        emptyMap()
    } catch (_: IllegalArgumentException) {
        // Not JSON, or a map that breaks off in its middle, which is no SerializationException.
        emptyMap()
    }

    private fun of(hostId: String) = folder / fileNameOf(hostId)

    private companion object {
        const val JSON = ".json"
    }
}
