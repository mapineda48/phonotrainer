package com.mapineda48.phonotrainer.e2e.watch

import com.mapineda48.phonotrainer.core.domain.api.ProgressRepository
import com.mapineda48.phonotrainer.core.domain.api.ShortRepository
import com.mapineda48.phonotrainer.core.domain.model.JobId
import com.mapineda48.phonotrainer.core.domain.model.ShortInfo
import javax.inject.Inject
import kotlin.time.Duration
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.TimeoutCancellationException
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeout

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
  /**
   * Marks every short of [id] seen and returns them, in timeline order. Fails, saying so, when the clip has no shorts
   * on this phone within [timeout].
   */
  suspend fun markSeen(id: JobId, timeout: Duration = SYNC_TIMEOUT): List<ShortInfo> {
    val all = try {
      withTimeout(timeout) { shorts.shorts(id).first { it.isNotEmpty() } }
    } catch (timedOut: TimeoutCancellationException) {
      throw AssertionError("No short of ${id.value} was on this phone within $timeout to be marked seen", timedOut)
    }
    all.forEach { short ->
      val length = (short.playEndMs - short.playStartMs).coerceAtLeast(1)
      progress.recordPlayed(short.id, playedMs = length, lengthMs = length)
    }
    return all
  }

  private companion object {
    /** As long as `TestSeeder` waits for a clip to reach this phone. */
    val SYNC_TIMEOUT = 30.seconds
  }
}
