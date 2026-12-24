package com.mapineda48.phonotrainer.core.player.feed

import com.google.common.truth.Truth.assertThat
import org.junit.Test

/**
 * The feed player's marks for work-plan WP-19's measurements (spec SC-08 and SC-09): a swipe's section ends at its
 * short's sound and only then, and the captions' lag is the position read minus the audio heard since that sound.
 * Cookies are numbered across every tracer of the process, so the tests compare them with each other, never with a
 * number.
 */
class FeedTracerTest {
  private data class Mark(val begins: Boolean, val cookie: Int)

  private class Recording(var enabled: Boolean = true) : TraceSink {
    val marks = mutableListOf<Mark>()
    val lags = mutableListOf<Long>()

    val begun: List<Int> get() = marks.filter { it.begins }.map { it.cookie }
    val ended: List<Int> get() = marks.filterNot { it.begins }.map { it.cookie }

    override fun isEnabled() = enabled

    override fun beginAsyncSection(name: String, cookie: Int) {
      assertThat(name).isEqualTo(FeedTrace.SWIPE_TO_SOUND)
      marks += Mark(begins = true, cookie)
    }

    override fun endAsyncSection(name: String, cookie: Int) {
      assertThat(name).isEqualTo(FeedTrace.SWIPE_TO_SOUND)
      marks += Mark(begins = false, cookie)
    }

    override fun setCounter(name: String, value: Long) {
      assertThat(name).isEqualTo(FeedTrace.CAPTION_LAG)
      lags += value
    }
  }

  private val sink = Recording()
  private val tracer = FeedTracer(sink)

  @Test
  fun aSwipesSectionEndsWhenItsShortSoundsAndOnlyOnce() {
    tracer.swiped()
    tracer.swipePlaying(playing = true, positionMs = 3_000, speed = 1f, clockKnown = true)
    tracer.soundStarted(playoutStartWallMs = 10_000)
    tracer.soundStarted(playoutStartWallMs = 12_000) // the same short again, after a pause: no swipe of its own
    tracer.swiped()
    tracer.swipePlaying(playing = true, positionMs = 0, speed = 1f, clockKnown = true)
    tracer.soundStarted(playoutStartWallMs = 20_000)

    val (first, second) = sink.begun
    assertThat(first).isNotEqualTo(second)
    assertThat(sink.marks).containsExactly(
      Mark(begins = true, first),
      Mark(begins = false, first),
      Mark(begins = true, second),
      Mark(begins = false, second),
    ).inOrder()
  }

  @Test
  fun twoPoolsSwipesNeverShareACookie() {
    // Today's set's feed stays on the back stack, its last swipe waiting for a sound, while a change's feed opens.
    val other = Recording()
    val otherTracer = FeedTracer(other)
    tracer.swiped()
    otherTracer.swiped()
    otherTracer.swipePlaying(playing = true, positionMs = 0, speed = 1f, clockKnown = true)
    otherTracer.soundStarted(playoutStartWallMs = 1_000)

    val waiting = sink.begun.single()
    val sounded = other.begun.single()
    assertThat(sounded).isNotEqualTo(waiting)
    // The trace pairs sections by name and cookie across the process: the other pool's sound ends only its own swipe.
    assertThat(other.ended).containsExactly(sounded)
    assertThat(sink.ended).isEmpty()
  }

  @Test
  fun aSwipeWhoseShortNeverSoundsLeavesItsSectionOpen() {
    // Left before its sound: a later sound belongs to another swipe, and ends only that one.
    tracer.swiped()
    tracer.swipePlaying(playing = true, positionMs = 0, speed = 1f, clockKnown = true)
    tracer.swiped()
    tracer.swipePlaying(playing = true, positionMs = 0, speed = 1f, clockKnown = true)
    tracer.soundStarted(playoutStartWallMs = 1_000)
    // Watch hidden, the focus refused or the audio unreadable: it could not play.
    tracer.swiped()
    tracer.swipePlaying(playing = false, positionMs = 0, speed = 1f, clockKnown = true)
    tracer.soundStarted(playoutStartWallMs = 2_000)
    // Paused before its sound.
    tracer.swiped()
    tracer.swipePlaying(playing = true, positionMs = 0, speed = 1f, clockKnown = true)
    tracer.interrupted()
    tracer.soundStarted(playoutStartWallMs = 3_000)

    assertThat(sink.begun).hasSize(4)
    assertThat(sink.begun).containsNoDuplicates()
    assertThat(sink.ended).containsExactly(sink.begun[1])
  }

  @Test
  fun theLagIsThePositionReadMinusTheAudioHeardSinceTheSound() {
    tracer.swiped()
    tracer.swipePlaying(playing = true, positionMs = 3_000, speed = 1f, clockKnown = true)
    tracer.positionRead(positionMs = 3_000, endMs = 5_000, nowWallMs = 9_990) // before the sound: nothing
    tracer.soundStarted(playoutStartWallMs = 10_000)
    tracer.positionRead(positionMs = 3_100, endMs = 5_000, nowWallMs = 10_100)
    tracer.positionRead(positionMs = 3_480, endMs = 5_000, nowWallMs = 10_500) // 20 ms behind the ears
    tracer.positionRead(positionMs = 4_030, endMs = 5_000, nowWallMs = 11_000) // 30 ms ahead
    // Past the short's end both stop at it.
    tracer.positionRead(positionMs = 5_000, endMs = 5_000, nowWallMs = 12_500)

    assertThat(sink.lags).containsExactly(0L, -20L, 30L, 0L).inOrder()
  }

  @Test
  fun atHalfSpeedTheHeardAudioMovesHalfAsFast() {
    tracer.swiped()
    tracer.swipePlaying(playing = true, positionMs = 1_000, speed = 0.5f, clockKnown = true)
    tracer.soundStarted(playoutStartWallMs = 10_000)
    tracer.positionRead(positionMs = 1_500, endMs = 9_000, nowWallMs = 11_000)
    tracer.positionRead(positionMs = 1_490, endMs = 9_000, nowWallMs = 11_000)

    assertThat(sink.lags).containsExactly(0L, -10L).inOrder()
  }

  @Test
  fun noLagIsCountedOnceTheClockMovesOnItsOwnOrWithoutTheTrace() {
    tracer.swiped()
    tracer.swipePlaying(playing = true, positionMs = 0, speed = 1f, clockKnown = true)
    tracer.soundStarted(playoutStartWallMs = 1_000)
    tracer.clockChanged() // a speed or loop change
    tracer.positionRead(positionMs = 500, endMs = 9_000, nowWallMs = 1_500)

    // A short that loops: its position jumps back by itself.
    tracer.swiped()
    tracer.swipePlaying(playing = true, positionMs = 0, speed = 1f, clockKnown = false)
    tracer.soundStarted(playoutStartWallMs = 2_000)
    tracer.positionRead(positionMs = 500, endMs = 9_000, nowWallMs = 2_500)

    // A pause, then the sound again: from where it stopped, which no one knows for sure.
    tracer.swiped()
    tracer.swipePlaying(playing = true, positionMs = 0, speed = 1f, clockKnown = true)
    tracer.soundStarted(playoutStartWallMs = 3_000)
    tracer.interrupted()
    tracer.soundStarted(playoutStartWallMs = 4_000)
    tracer.positionRead(positionMs = 900, endMs = 9_000, nowWallMs = 4_500)
    assertThat(sink.lags).isEmpty()

    // The trace off: nothing at all, and nothing ended later.
    sink.enabled = false
    tracer.swiped()
    tracer.swipePlaying(playing = true, positionMs = 0, speed = 1f, clockKnown = true)
    sink.enabled = true
    tracer.soundStarted(playoutStartWallMs = 5_000)
    sink.enabled = false
    tracer.positionRead(positionMs = 100, endMs = 9_000, nowWallMs = 5_100)
    assertThat(sink.lags).isEmpty()
    // The three swipes with the trace on, each ended at its sound; none for the fourth.
    assertThat(sink.marks).hasSize(6)
  }
}
