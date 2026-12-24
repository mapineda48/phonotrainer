package com.mapineda48.phonotrainer.core.player.feed

import android.os.Trace
import java.util.concurrent.atomic.AtomicInteger

/**
 * The feed player's marks in the system trace, for work-plan WP-19's measurements of the release-like build with and
 * without the Baseline Profile (architecture 21.6): `:baselineprofile`'s FeedBenchmark reads them from the trace that
 * Macrobenchmark records, the only way a black-box test sees when a short's sound starts. Nothing is written while
 * the trace is off, which it is on every learner's phone.
 */
object FeedTrace {
  /**
   * Spec SC-08: an async section per swipe, from the pool's settle on another short with autoplay (Watch calls it
   * when the pager settles) until Media3 reports that short's audio output advancing (`onAudioPositionAdvancing`,
   * which follows the audio track's own timestamps, so the section ends a little after the sound really started). A
   * swipe whose short never sounds (left first, paused, a seek, Watch hidden, an error) leaves its section open: no
   * duration, never a short one.
   */
  const val SWIPE_TO_SOUND = "PhonoSwipeToSound"

  /**
   * Spec SC-09: a counter, set at every read of the position the captions follow (`positionMs()`), of that position
   * minus the audio being heard, in ms: the position the swiped short's audio started from plus the wall time since
   * its output started (`playoutStartSystemTimeMs`), at its speed. Counted from a swipe's sound on, until a pause, a
   * seek, a speed or loop change or another short; positive when the captions run ahead of the ears.
   */
  const val CAPTION_LAG = "PhonoCaptionLagMs"
}

/** Where the marks go: the platform's trace, or a test's record. */
internal interface TraceSink {
  fun isEnabled(): Boolean

  fun beginAsyncSection(name: String, cookie: Int)

  fun endAsyncSection(name: String, cookie: Int)

  fun setCounter(name: String, value: Long)
}

/** `android.os.Trace` (API 29, the app's minimum). */
internal object SystemTrace : TraceSink {
  override fun isEnabled(): Boolean = Trace.isEnabled()

  override fun beginAsyncSection(name: String, cookie: Int) = Trace.beginAsyncSection(name, cookie)

  override fun endAsyncSection(name: String, cookie: Int) = Trace.endAsyncSection(name, cookie)

  override fun setCounter(name: String, value: Long) = Trace.setCounter(name, value)
}

/**
 * The pool's side of [FeedTrace]: one swipe's section waiting for its sound, and the anchor of the heard audio that
 * the caption lag is measured against. Main thread only, as the pool.
 *
 * The trace pairs an async section's end with its beginning by name and cookie across the whole process, and one
 * process holds several pools (a feed stays on the back stack while another opens), so the cookies come from one
 * counter for every tracer: a section one pool left open is never closed by another pool's swipe.
 */
internal class FeedTracer(private val sink: TraceSink = SystemTrace) {
  /** The cookie of the swipe section waiting for its sound, or null. */
  private var waiting: Int? = null

  /** The swiped short's start, known before its sound: (position in ms, speed); null when the clock is not known. */
  private var start: Pair<Long, Float>? = null

  /** The heard audio's clock once the swiped short sounds, or null. */
  private var anchor: Anchor? = null

  /** The pool settled on another short with autoplay. */
  fun swiped() {
    interrupted()
    if (!sink.isEnabled()) return
    val next = cookies.incrementAndGet()
    sink.beginAsyncSection(FeedTrace.SWIPE_TO_SOUND, next)
    waiting = next
  }

  /**
   * The swiped short was asked to play from [positionMs] at [speed] ([playing]), or could not be ([playing] false:
   * Watch hidden, the audio focus refused, its audio unreadable). [clockKnown] is false when its position will jump on
   * its own (a loop), so no lag is measured.
   */
  fun swipePlaying(playing: Boolean, positionMs: Long, speed: Float, clockKnown: Boolean) {
    if (!playing) {
      interrupted()
      return
    }
    start = if (clockKnown) positionMs to speed else null
  }

  /** The current short's audio output started at [playoutStartWallMs] (`System.currentTimeMillis` ms). */
  fun soundStarted(playoutStartWallMs: Long) {
    waiting?.let { sink.endAsyncSection(FeedTrace.SWIPE_TO_SOUND, it) }
    waiting = null
    anchor = start?.let { (position, speed) -> Anchor(position, playoutStartWallMs, speed) }
    start = null
  }

  /** The position of the current short jumped or its speed changed: no lag until the next swipe sounds. */
  fun clockChanged() {
    start = null
    anchor = null
  }

  /** The swiped short will not sound from where it was (a pause, a seek, another short, Watch hidden, an error). */
  fun interrupted() {
    waiting = null
    clockChanged()
  }

  /** The captions' clock was read: [positionMs] of a short that ends at [endMs], at [nowWallMs]. */
  fun positionRead(positionMs: Long, endMs: Long, nowWallMs: Long) {
    val heard = anchor?.heardAt(nowWallMs, endMs) ?: return
    if (sink.isEnabled()) sink.setCounter(FeedTrace.CAPTION_LAG, positionMs - heard)
  }

  /** The audio heard from [wallMs] on: [positionMs] then, moving at [speed]. */
  private class Anchor(val positionMs: Long, val wallMs: Long, val speed: Float) {
    fun heardAt(nowWallMs: Long, endMs: Long): Long =
      (positionMs + ((nowWallMs - wallMs).coerceAtLeast(0) * speed).toLong()).coerceAtMost(endMs)
  }

  private companion object {
    /** The process's swipe sections, numbered once for every tracer. */
    val cookies = AtomicInteger()
  }
}
