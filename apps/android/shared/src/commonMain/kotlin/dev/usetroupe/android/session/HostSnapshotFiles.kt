package dev.usetroupe.android.session

import dev.usetroupe.android.core.data.domain.HostSnapshot
import dev.usetroupe.android.core.data.domain.HostSnapshots
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.core.model.platform.sha256Hex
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
import kotlinx.serialization.SerializationException
import okio.IOException
import okio.Path

/** [HostSnapshots] as one JSON file for each computer, in [folder]. A file it cannot read is as good as none. */
class HostSnapshotFiles(private val folder: Path, private val io: CoroutineContext = ioDispatcher) : HostSnapshots {
    private val files = Mutex()

    override suspend fun load(hostId: String): HostSnapshot? = work {
        val file = file(hostId).takeIf { disk.exists(it) } ?: return@work null
        try {
            TroupeJson.decodeFromString(HostSnapshot.serializer(), file.readText())
        } catch (_: SerializationException) {
            null
        }
    }

    override suspend fun save(hostId: String, snapshot: HostSnapshot) {
        work {
            disk.createDirectories(folder)
            file(hostId).replaceText(TroupeJson.encodeToString(HostSnapshot.serializer(), snapshot))
        }
    }

    /** Forgets the computers that were removed from this phone. */
    suspend fun keepOnly(hostIds: Collection<String>) {
        work {
            val kept = hostIds.mapTo(HashSet()) { file(it).name }
            folder.children().filterNot { it.name in kept }.forEach(Path::remove)
        }
    }

    private suspend fun <T> work(block: () -> T?): T? = withContext(io) {
        files.withLock {
            try {
                block()
            } catch (_: IOException) {
                null
            }
        }
    }

    private fun file(hostId: String) = folder / "${fileNameOf(hostId)}.json"
}

/** An id comes from the computer and can hold any character. */
internal fun fileNameOf(id: String): String = sha256Hex(id.encodeToByteArray())
