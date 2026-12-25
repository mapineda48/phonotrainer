package com.mapineda48.phonotrainer.core.connectivity.pairing

import androidx.room.withTransaction
import androidx.sqlite.db.SupportSQLiteDatabase
import com.mapineda48.phonotrainer.core.database.library.LibraryDatabase
import com.mapineda48.phonotrainer.core.domain.model.LibraryId
import com.mapineda48.phonotrainer.core.domain.model.ServerId
import javax.inject.Inject

/** What the library database of this phone says of the computers it belonged to. */
internal interface ForgetCleanup {
  /**
   * "Forget this computer" (architecture 6.3, spec 7.9): the computer's active clips are tagged `FORGOTTEN_COMPUTER` and
   * stay; the requests that computer had accepted (they carry its job id) stop being followed and are removed; waiting
   * requests stay, untargeted, for the next computer paired; the operations waiting for that computer (cancel, remove,
   * re-run) are dropped, since they belong to its jobs.
   */
  suspend fun forget(serverId: ServerId)

  /**
   * This phone is paired with [serverId], whose library is [libraryId], and with no other computer. Every clip of that
   * library is its own, whichever computer it came from: a library that moves to another computer, and one that was
   * paired with the old application, keep their copies (docs/phone-link.md 3.6). What belonged to any other library is
   * left as [forget] leaves it. Doing it again changes nothing.
   */
  suspend fun handOver(serverId: ServerId, libraryId: LibraryId)
}

/**
 * [ForgetCleanup] in one transaction of `library.db`. The `clip`, `request` and `request_op` queries belong to WP-08's
 * and WP-09's DAOs, which have no query for this; until they do (change request in WP-07's hand-off), the statements are
 * written here against the frozen schema of architecture 4.2. A removed request's copy under `requests/<id>/` is swept
 * as an orphan by `:core:requests` at the next start.
 */
internal class RoomForgetCleanup @Inject constructor(private val database: LibraryDatabase) : ForgetCleanup {
  override suspend fun forget(serverId: ServerId) = inOneGo {
    execSQL(
      "UPDATE clip SET origin = 'FORGOTTEN_COMPUTER' WHERE origin = 'ACTIVE' AND server_id = ?",
      arrayOf<Any>(serverId.value),
    )
    execSQL("DELETE FROM request WHERE job_id IS NOT NULL")
    execSQL("UPDATE request SET target_server_id = NULL WHERE job_id IS NULL")
    execSQL("DELETE FROM request_op WHERE state = 'PENDING'")
  }

  override suspend fun handOver(serverId: ServerId, libraryId: LibraryId) = inOneGo {
    val server = serverId.value
    val library = libraryId.value
    execSQL("UPDATE clip SET origin = 'ACTIVE', server_id = ? WHERE library_id = ?", arrayOf<Any>(server, library))
    execSQL(
      "UPDATE clip SET origin = 'FORGOTTEN_COMPUTER' WHERE origin = 'ACTIVE' AND server_id != ?", arrayOf<Any>(server),
    )
    // The jobs of a library go with it: what was asked of the other computer about them holds for this one.
    execSQL(
      "DELETE FROM request WHERE job_id IS NOT NULL AND target_server_id IS NOT ? " +
        "AND job_id NOT IN (SELECT job_id FROM clip WHERE library_id = ?)",
      arrayOf<Any>(server, library),
    )
    execSQL("UPDATE request SET target_server_id = ? WHERE job_id IS NOT NULL", arrayOf<Any>(server))
    execSQL(
      "UPDATE request SET target_server_id = NULL WHERE job_id IS NULL AND target_server_id IS NOT ?",
      arrayOf<Any>(server),
    )
    execSQL(
      "DELETE FROM request_op WHERE state = 'PENDING' AND job_id IS NOT NULL " +
        "AND job_id NOT IN (SELECT job_id FROM clip WHERE server_id = ?) " +
        "AND job_id NOT IN (SELECT job_id FROM request WHERE job_id IS NOT NULL)",
      arrayOf<Any>(server),
    )
  }

  private suspend fun inOneGo(change: SupportSQLiteDatabase.() -> Unit) =
    database.withTransaction { database.openHelper.writableDatabase.change() }
}
