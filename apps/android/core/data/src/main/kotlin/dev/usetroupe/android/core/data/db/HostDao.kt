package dev.usetroupe.android.core.data.db

import androidx.room.Dao
import androidx.room.Insert
import androidx.room.OnConflictStrategy
import androidx.room.Query
import androidx.room.Update
import kotlinx.coroutines.flow.Flow

/** Saved hosts (spec §6.1). */
@Dao
interface HostDao {
    /** Every host: online first by name, then offline by name, archived in their own group. */
    @Query(
        """
        SELECT * FROM hosts
        ORDER BY archived ASC, last_seen_at DESC, name COLLATE NOCASE ASC
        """
    )
    fun observeAll(): Flow<List<HostEntity>>

    /** Unarchived hosts only, the list the host picker shows. */
    @Query("SELECT * FROM hosts WHERE archived = 0 ORDER BY name COLLATE NOCASE ASC")
    fun observeActive(): Flow<List<HostEntity>>

    @Query("SELECT * FROM hosts WHERE host_id = :hostId")
    fun observe(hostId: String): Flow<HostEntity?>

    @Query("SELECT * FROM hosts WHERE host_id = :hostId")
    suspend fun find(hostId: String): HostEntity?

    @Query("SELECT COUNT(*) FROM hosts")
    suspend fun count(): Int

    @Insert(onConflict = OnConflictStrategy.ABORT)
    suspend fun insert(host: HostEntity)

    @Update
    suspend fun update(host: HostEntity)

    @Query("UPDATE hosts SET last_seen_at = :lastSeenAt WHERE host_id = :hostId")
    suspend fun updateLastSeen(hostId: String, lastSeenAt: Long)

    @Query("UPDATE hosts SET last_route_by_network = :json WHERE host_id = :hostId")
    suspend fun updateLastRouteByNetwork(hostId: String, json: String)

    @Query("UPDATE hosts SET archived = :archived WHERE host_id = :hostId")
    suspend fun setArchived(hostId: String, archived: Boolean)

    @Query("DELETE FROM hosts WHERE host_id = :hostId")
    suspend fun delete(hostId: String)
}
