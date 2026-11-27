package com.mapineda48.phonotrainer.e2e.watch

import com.mapineda48.phonotrainer.core.domain.api.ProgressRepository
import com.mapineda48.phonotrainer.core.domain.api.ShortRepository
import com.mapineda48.phonotrainer.core.domain.model.JobId
import com.mapineda48.phonotrainer.core.domain.model.ShortInfo
import javax.inject.Inject
import kotlinx.coroutines.flow.first

/**
 * The Watch area's stand-in for `TestSeeder.markSeen` until the seeder has it (change request CR-WP17-SEEN): every
 * short of a clip on this phone counts as seen now, through the app's own `ProgressRepository`, as if the learner had
 * played each one through in the feed (spec F-06-AC11). Once `TestSeeder.markSeen` exists, the area calls it and this
 * file goes.
 */
class SeenShorts @Inject constructor(
  private val shorts: ShortRepository,
  private val progress: ProgressRepository,
) {
  /** Marks every short of [id] seen and returns them, in timeline order. */
  suspend fun markSeen(id: JobId): List<ShortInfo> {
    val all = shorts.shorts(id).first { it.isNotEmpty() }
    all.forEach { short ->
      val length = (short.playEndMs - short.playStartMs).coerceAtLeast(1)
      progress.recordPlayed(short.id, playedMs = length, lengthMs = length)
    }
    return all
  }
}
