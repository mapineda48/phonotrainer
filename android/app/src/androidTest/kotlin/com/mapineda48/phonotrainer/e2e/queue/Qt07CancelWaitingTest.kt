package com.mapineda48.phonotrainer.e2e.queue

import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.domain.model.RequestAction
import com.mapineda48.phonotrainer.core.domain.model.RequestState
import com.mapineda48.phonotrainer.core.testing.computer.JobStatus
import com.mapineda48.phonotrainer.core.ui.R as UiR
import com.mapineda48.phonotrainer.feature.requests.R
import com.mapineda48.phonotrainer.feature.requests.RequestsTags
import dagger.hilt.android.testing.HiltAndroidTest
import org.junit.Test

/**
 * QT-7 (spec 7.12; 7.7 Ordering and Cancellation; F-20-AC5): the learner cancels a request the computer already has
 * while the computer is out of reach. The card reads "Cancel waiting for your computer", and at the next connection the
 * cancel reaches the computer before a request made after it.
 */
@HiltAndroidTest
class Qt07CancelWaitingTest : QueueTortureTest() {
  @Test
  fun aCancelMadeOutOfReachWaitsAndReachesTheComputerBeforeAnyNewRequest() {
    phono.launch()
    queue.pair()
    val sent = queue.addLink(SENT)
    val job = queue.awaitRequest(sent, "the link accepted by the computer") { it.jobId != null }.jobId!!

    // Out of reach, the learner cancels it: confirmed, it waits on this phone with "Undo".
    queue.computerOutOfReach()
    queue.tapOnCard(sent, RequestAction.CANCEL)
    queue.awaitDialog(RequestsTags.CANCEL_DIALOG, R.string.requests_cancel_body_offline)
    queue.confirmCancel()
    val waiting = queue.awaitRequest(sent, "the cancel waiting for the computer") { it.state == RequestState.CANCEL_WAITING }
    assertThat(waiting.actions).contains(RequestAction.UNDO_CANCEL)
    queue.awaitCard(sent, queue.words(UiR.string.request_state_cancel_waiting))
    assertThat(queue.calls().none { it.path == QueueRobot.cancelPath(job) }).isTrue()

    // A new request made afterwards, still out of reach.
    val later = queue.addLink(LATER)
    queue.awaitCard(later, queue.words(UiR.string.request_state_waiting))

    // At the next connection the cancel goes first, then the new link.
    val mark = queue.calls().size
    queue.computerBack()
    queue.awaitRequest(sent, "the cancel confirmed by the computer") { it.state == RequestState.CANCELLED }
    queue.awaitRequest(later, "the later link accepted") { it.jobId != null }
    val calls = queue.calls().drop(mark)
    val cancel = calls.indexOfFirst { it.method == "POST" && it.path == QueueRobot.cancelPath(job) }
    val link = calls.indexOfFirst { it.method == "POST" && it.path == QueueRobot.LINKS_PATH }
    assertThat(cancel).isAtLeast(0)
    assertThat(link).isGreaterThan(cancel)
    assertThat(queue.computer.job(job)?.status).isEqualTo(JobStatus.CANCELLED)
    assertThat(queue.computer.jobsWithKey(later)).hasSize(1)
    queue.awaitCard(sent, queue.words(UiR.string.request_failure_cancelled_title))
  }

  private companion object {
    const val SENT = "https://youtu.be/qt07sent000"
    const val LATER = "https://youtu.be/qt07later00"
  }
}
