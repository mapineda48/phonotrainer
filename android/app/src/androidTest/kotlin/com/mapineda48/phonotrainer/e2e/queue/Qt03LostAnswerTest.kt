package com.mapineda48.phonotrainer.e2e.queue

import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.domain.model.RequestState
import com.mapineda48.phonotrainer.core.ui.R as UiR
import com.mapineda48.phonotrainer.core.ui.component.RequestRowCopy
import dagger.hilt.android.testing.HiltAndroidTest
import org.junit.Test

/**
 * QT-3 (spec 7.12; 7.7 Sending and idempotency; SC-05): the computer creates the job of a link, and its answer is lost on
 * the way back. The phone goes on with the same key (OkHttp's retry of the dropped call, or the next attempt, which
 * the computer answers with the job it already has; or the listing, which names the job of this key), so the computer
 * still has exactly one job for it and the phone shows that job.
 */
@HiltAndroidTest
class Qt03LostAnswerTest : QueueTortureTest() {
  @Test
  fun anAnswerLostAfterTheJobWasCreatedLeavesExactlyOneJobAndThePhoneShowsIt() {
    phono.launch()
    queue.pair()
    queue.computer.applyThenDrop(QueueRobot.LINKS_PATH)

    val id = queue.addLink(LINK)

    val shown = queue.awaitRequest(id, "the link showing the computer's job", drive = queue::syncNow) {
      it.jobId != null && it.state == RequestState.IN_LINE
    }
    val job = queue.computer.jobsWithKey(id)
    assertThat(job).hasSize(1)
    assertThat(queue.computer.jobs).hasSize(1)
    assertThat(shown.jobId).isEqualTo(job.single().id)

    // The first answer never left the computer; any later creation with this key was answered with the same job (200).
    val linkPosts = queue.calls().filter { it.method == "POST" && it.path == QueueRobot.LINKS_PATH }
    assertThat(linkPosts.first().status).isNull()
    assertThat(linkPosts.drop(1).map { it.status }).doesNotContain(201)

    queue.awaitCard(id, queue.words(UiR.string.request_state_in_line, RequestRowCopy.ordinal(1)))
  }

  private companion object {
    const val LINK = "https://youtu.be/qt03lostans"
  }
}
