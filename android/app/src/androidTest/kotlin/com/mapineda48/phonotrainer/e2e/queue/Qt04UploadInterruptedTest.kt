package com.mapineda48.phonotrainer.e2e.queue

import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.domain.model.RequestState
import com.mapineda48.phonotrainer.core.ui.R as UiR
import com.mapineda48.phonotrainer.core.ui.component.RequestRowCopy
import dagger.hilt.android.testing.HiltAndroidTest
import java.time.Duration
import java.util.Locale
import org.junit.Test

/**
 * QT-4, v1-core (spec 7.12; 7.7 Uploads; architecture 8.5): an upload stops arriving at 60 % because Wi-Fi drops for two
 * minutes. The computer gives up on the silent body after 30 s (server-contract 6.6); the request waits on this phone,
 * nothing failed; when Wi-Fi is back the upload restarts from zero with the same key, completes, and the computer has
 * exactly one job for it.
 */
@HiltAndroidTest
class Qt04UploadInterruptedTest : QueueTortureTest() {
  @Test
  fun anUploadCutAtSixtyPercentRestartsWhenWiFiReturnsAndMakesExactlyOneJob() {
    phono.launch()
    queue.pair()
    val bytes = QueueRobot.bytes(VIDEO_BYTES, salt = 4)
    val stallAt = VIDEO_BYTES * STALL_PERCENT / 100L
    queue.computer.stallUpload(afterBytes = stallAt)

    val id = queue.shareVideos(listOf(VIDEO to bytes)).single()
    val key = id.value.lowercase(Locale.ROOT)

    // The body stops arriving at 60 %: the computer holds what came, and the request is being sent.
    queue.await("the upload stalled at 60 % on the computer") {
      queue.computer.uploadsInFlight.any { it.clientRequestId.value.lowercase(Locale.ROOT) == key && it.receivedBytes >= stallAt }
    }
    assertThat(queue.request(id).state).isEqualTo(RequestState.SENDING)

    // Wi-Fi drops for two minutes: the computer abandons the silent body, and the phone keeps the request waiting.
    queue.offline()
    world.time.advanceBy(Duration.ofMinutes(2))
    val waiting = queue.awaitRequest(id, "the cut upload waiting on this phone") { it.state == RequestState.WAITING }
    assertThat(waiting.jobId).isNull()
    assertThat(queue.computer.jobsWithKey(id)).isEmpty()
    queue.openRequests()
    queue.awaitCard(id, queue.words(UiR.string.request_state_waiting))

    // Wi-Fi is back once the retry is due (30 s after the failed attempt): the upload starts again and completes.
    world.time.advanceBy(Duration.ofSeconds(RETRY_S))
    queue.backOnWifi()
    val sent = queue.awaitRequest(id, "the upload accepted by the computer", drive = queue::syncNow) { it.jobId != null }

    val job = queue.computer.jobsWithKey(id)
    assertThat(job).hasSize(1)
    assertThat(queue.computer.jobs).hasSize(1)
    assertThat(sent.jobId).isEqualTo(job.single().id)
    assertThat(job.single().sourceBytes).isEqualTo(bytes)
    // v1-core restarts from zero: the last body the computer accepted is the whole file, under the same key.
    val puts = queue.calls().filter { it.method == "PUT" && it.path.lowercase(Locale.ROOT) == "${QueueRobot.UPLOADS_PATH}/$key" }
    assertThat(puts.size).isAtLeast(2)
    assertThat(puts.first().status).isNotIn(listOf(200, 201))
    assertThat(puts.last().status).isAnyOf(200, 201)
    assertThat(puts.last().bodySize).isEqualTo(VIDEO_BYTES.toLong())

    queue.awaitCard(id, queue.words(UiR.string.request_state_in_line, RequestRowCopy.ordinal(1)))
  }

  private companion object {
    const val VIDEO = "Wi-Fi drop.mp4"
    const val VIDEO_BYTES = 160 * 1024
    const val STALL_PERCENT = 60
    const val RETRY_S = 31L
  }
}
