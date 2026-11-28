package com.mapineda48.phonotrainer.e2e.queue

import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.domain.model.ClipAvailability
import com.mapineda48.phonotrainer.core.testing.computer.FixtureClips
import com.mapineda48.phonotrainer.core.testing.computer.JobSeed
import com.mapineda48.phonotrainer.core.ui.R as UiR
import com.mapineda48.phonotrainer.e2e.library.LibraryRobot
import dagger.hilt.android.testing.HiltAndroidTest
import kotlinx.coroutines.runBlocking
import org.junit.Test

/**
 * QT-9 (spec 7.12; 7.8: every artifact resumes with `Range` and is verified before it replaces anything; a clip is "On
 * this phone" only when its study pack is complete and verified; F-21-AC3): the clip's audio stops arriving at 70 %.
 * The download resumes (the download work runs again, or the next sync pass starts it) from where it stopped, never
 * from zero; the clip is being brought until then, and "On this phone" only once its audio is complete and verified:
 * the file kept on the phone is the computer's, byte for byte.
 */
@HiltAndroidTest
class Qt09InterruptedDownloadTest : QueueTortureTest() {
  private val library by lazy { LibraryRobot(compose, phono) }

  @Test
  fun aStudyPackCutAtSeventyPercentResumesFromThereAndIsOnThisPhoneOnlyOnceVerified() {
    phono.launch()
    queue.pair()
    val content = FixtureClips.mkAnalysis.contentFor(TITLE, separateDialogue = false)
    val audioBytes = content.audioMix.size.toLong()
    val cutAt = audioBytes * CUT_PERCENT / PERCENT
    queue.computer.truncate(AUDIO_MIX, atBytes = cutAt)
    val id = queue.computer.addJob(JobSeed(title = TITLE, audioOnly = true, content = content))
    queue.recordAvailability(id)

    // A sync pass brings the clip data, then the audio, whose first download stops at 70 %.
    queue.syncNow()
    val audio = QueueRobot.artifactPath(id, AUDIO_MIX)
    queue.await("the audio's first download, cut by the computer") {
      queue.calls().any { it.method == "GET" && it.path == audio }
    }

    // The download resumes, and the clip is on this phone once the rest of the audio arrived and was verified.
    queue.await("the clip on this phone after the download resumed", drive = queue::syncNow) { queue.onThisPhone(id) }
    val gets = queue.calls().filter { it.method == "GET" && it.path == audio }
    assertWithMessage("the downloads of the audio").that(gets).hasSize(2)
    assertThat(gets.first().headers.keys.none { it.equals(RANGE, ignoreCase = true) }).isTrue()
    val range = gets.last().headers.entries.single { it.key.equals(RANGE, ignoreCase = true) }.value
    val resumedFrom = range.removePrefix("bytes=").substringBefore('-').toLong()
    assertThat(resumedFrom).isAtLeast(cutAt)
    assertThat(resumedFrom).isLessThan(audioBytes)
    assertThat(gets.last().status).isEqualTo(PARTIAL_CONTENT)

    // Verified: what the phone kept is the computer's audio, whole; until then the clip was being brought.
    val kept = checkNotNull(runBlocking { world.content.media(id) }) { "no media of ${id.value} on this phone" }
    assertThat(kept.audioMix.readBytes()).isEqualTo(content.audioMix)
    val seen = queue.availabilities(id)
    assertWithMessage("the availabilities of the clip").that(seen.last()).isEqualTo(ClipAvailability.OnThisPhone)
    assertWithMessage("the availabilities of the clip").that(seen.count { it == ClipAvailability.OnThisPhone }).isEqualTo(1)
    assertWithMessage("the availabilities of the clip").that(seen.dropLast(1).any { it is ClipAvailability.Bringing }).isTrue()

    library.open()
    library.scrollTo(id)
    queue.awaitRow(id, queue.words(UiR.string.ui_availability_on_phone))
  }

  private companion object {
    const val TITLE = "A download cut short"
    const val AUDIO_MIX = "audio_mix"
    const val CUT_PERCENT = 70
    const val PERCENT = 100
    const val PARTIAL_CONTENT = 206
    const val RANGE = "Range"
  }
}
