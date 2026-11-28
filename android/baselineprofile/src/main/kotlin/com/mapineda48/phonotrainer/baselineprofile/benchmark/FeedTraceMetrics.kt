package com.mapineda48.phonotrainer.baselineprofile.benchmark

import androidx.benchmark.macro.ExperimentalMetricApi
import androidx.benchmark.macro.TraceMetric
import androidx.benchmark.traceprocessor.TraceProcessor
import kotlin.math.abs

/**
 * The marks the app's feed player writes to the trace (`:core:player`'s `FeedTrace`, whose names these copy; a black
 * box cannot see when a short's sound starts): spec SC-08 and SC-09 measured on the release-like build, without and
 * with the Baseline Profile. Nothing links the copies to the app's names, so a mark missing from an iteration's trace
 * (renamed, or the app's tracing off) fails that iteration rather than reading as a perfect result.
 */
internal object FeedTraceNames {
  /** SC-08: an async section per swipe, from the pool's settle on the next short to that short's sound. */
  const val SWIPE_TO_SOUND = "PhonoSwipeToSound"

  /** SC-09: a counter at every read of the captions' clock, that position minus the heard audio's, in ms. */
  const val CAPTION_LAG = "PhonoCaptionLagMs"
}

/**
 * Spec SC-08 (swipe to sound ≤ 300 ms at p90), from every swipe's section in the iteration:
 * - `swipeToSoundMs` (sampled, so its P90 over every iteration's swipes is SC-08's): each section that ended, in ms.
 *   A section ends when Media3 reports the audio output advancing, a little after the sound really started, so each
 *   value is an upper bound.
 * - `swipesWithoutSoundCount`: sections still open when a later swipe began, swipes left before their sound.
 * - `swipesUnheardAtTraceEndCount`: 1 when the iteration's last section was still open as the trace ended, a swipe
 *   whose sound came after the measure block or never: it cannot be in `swipeToSoundMs`, and if it is a slow one
 *   SC-08's p90 reads low. Every iteration should read 0.
 *
 * The sections are read with SQL, the open ones included: `TraceProcessor.Session.querySlices` drops every slice that
 * has not ended, so it would count no swipe as unheard at all. Every iteration swipes, so one without a section fails.
 */
@OptIn(ExperimentalMetricApi::class)
internal class SwipeToSoundMetric : TraceMetric() {
  override fun getMeasurements(captureInfo: CaptureInfo, traceSession: TraceProcessor.Session): List<Measurement> {
    val durations = traceSession.query(sections(FeedTraceNames.SWIPE_TO_SOUND, captureInfo.targetPackageName))
      .map { it.long("dur") }
      .toList()
    if (durations.isEmpty()) error(missing(FeedTraceNames.SWIPE_TO_SOUND, "section"))
    val open = durations.count { it < 0 }
    val lastOpen = if (durations.last() < 0) 1 else 0
    return listOf(
      Measurement("swipeToSoundMs", durations.filter { it >= 0 }.map { it / NS_PER_MS }),
      Measurement("swipesWithoutSoundCount", (open - lastOpen).toDouble()),
      Measurement("swipesUnheardAtTraceEndCount", lastOpen.toDouble()),
    )
  }

  /** The durations of the app's async sections [name] in the order they began, -1 for one that never ended. */
  private fun sections(name: String, packageName: String): String =
    """
    SELECT slice.dur AS dur
    FROM slice
    JOIN process_track ON slice.track_id = process_track.id
    JOIN process USING(upid)
    WHERE (slice.name = '$name' OR process_track.name = '$name') AND process.name LIKE '$packageName%'
    ORDER BY slice.ts
    """.trimIndent()
}

/**
 * Spec SC-09 (caption highlight within 60 ms of the heard audio), the player's side of it: every read of the captions'
 * clock in the iteration, how far it was from the audio heard then by the audio clock, in ms: `captionLagAbsMs`
 * (sampled, so P50 to P99 over every read), and per iteration the largest (`captionLagMaxAbsMs`) and the mean with its
 * sign (`captionLagMeanMs`, negative when the captions trail the ears). It leaves out the frame that draws the
 * highlight (Watch reads the clock every 16 ms tick and draws after it) and the audio output's own latency, which the
 * audio clock shares with the position. Every iteration's swipes sound, so one without a read fails.
 */
@OptIn(ExperimentalMetricApi::class)
internal class CaptionLagMetric : TraceMetric() {
  override fun getMeasurements(captureInfo: CaptureInfo, traceSession: TraceProcessor.Session): List<Measurement> {
    val lags = traceSession.query(counterValues(FeedTraceNames.CAPTION_LAG, captureInfo.targetPackageName))
      .map { it.double("value") }
      .toList()
    if (lags.isEmpty()) error(missing(FeedTraceNames.CAPTION_LAG, "counter value"))
    return listOf(
      Measurement("captionLagAbsMs", lags.map(::abs)),
      Measurement("captionLagMaxAbsMs", lags.maxOf(::abs)),
      Measurement("captionLagMeanMs", lags.average()),
    )
  }

  /** The values of the app's counter [name] (`Trace.setCounter`) in the order they were set. */
  private fun counterValues(name: String, packageName: String): String =
    """
    SELECT counter.value AS value
    FROM counter
    JOIN process_counter_track ON counter.track_id = process_counter_track.id
    JOIN process USING(upid)
    WHERE process_counter_track.name = '$name' AND process.name LIKE '$packageName%'
    ORDER BY counter.ts
    """.trimIndent()
}

/** Why an iteration that swiped has no [kind] named [name] in its trace. */
private fun missing(name: String, kind: String): String =
  "no $kind $name in the iteration's trace: the app's mark is renamed (FeedTraceNames copies :core:player's " +
    "FeedTrace) or its tracing is off"

private const val NS_PER_MS = 1_000_000.0
