package com.mapineda48.phonotrainer.e2e.queue

import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.common.retry.RetrySchedule
import com.mapineda48.phonotrainer.core.connectivity.ConnectivityRules
import com.mapineda48.phonotrainer.core.domain.model.ComputerStatus
import com.mapineda48.phonotrainer.core.domain.model.RequestState
import com.mapineda48.phonotrainer.core.notifications.AndroidNotifier
import com.mapineda48.phonotrainer.core.testing.computer.JobStage
import com.mapineda48.phonotrainer.core.testing.computer.JobStatus
import com.mapineda48.phonotrainer.core.ui.R as UiR
import com.mapineda48.phonotrainer.core.ui.component.RequestRowCopy
import com.mapineda48.phonotrainer.feature.requests.R
import dagger.hilt.android.testing.HiltAndroidTest
import org.junit.Test

/**
 * QT-5 (spec 7.12; 7.7 Retries, "Job interrupted by a computer restart"; architecture 8.6): a file request is being
 * analyzed when the computer process restarts. The phone re-runs it once by itself (the computer's new job replaces the
 * interrupted one) and says nothing needs the learner, neither in Requests nor as a notification; interrupted again,
 * it shows "Needs your attention", notified once, and nothing more is re-run. "By itself" is what time does: the
 * restart closes the job channel, the phone checks again 5 s later (spec 7.5) and finds the computer; no "Sync now".
 * A re-run the computer cannot take yet waits for its retry, and the listings that report the same interruption
 * meanwhile are that one interruption, not a second.
 */
@HiltAndroidTest
class Qt05ComputerRestartTest : QueueTortureTest() {
  @Test
  fun anInterruptedAnalysisRunsAgainOnceAndASecondInterruptionNeedsTheLearner() {
    queue.allowNotifications()
    phono.launch()
    queue.pair()
    val id = queue.shareVideos(listOf(VIDEO to QueueRobot.bytes(VIDEO_BYTES, salt = 5))).single()
    val first = queue.awaitRequest(id, "the file accepted by the computer") { it.jobId != null }.jobId!!

    // Analyzing on the computer, and the phone shows it.
    queue.computer.progress(first, JobStage.TRANSCRIBE, ANALYZED_PERCENT)
    queue.awaitRequest(id, "the file analyzing", drive = queue::syncNow) { it.state == RequestState.ANALYZING }
    queue.openRequests()
    queue.awaitCard(id, queue.words(UiR.string.request_state_analyzing, ANALYZED_PERCENT))

    // The computer restarts: the job is interrupted, and the phone re-runs it once, by itself.
    queue.recordStates(id)
    restartAndReconnect()
    val again = queue.awaitRequest(id, "the automatic re-run accepted") { it.jobId != null && it.jobId != first }.jobId!!
    assertThat(queue.computer.job(again)?.rerunOf).isEqualTo(first)
    assertThat(queue.computer.job(first)).isNull()
    assertThat(queue.calls().count { it.method == "POST" && it.path == QueueRobot.rerunPath(first) && it.status == CREATED })
      .isEqualTo(1)
    // The first interruption never needed the learner: after two more passes nothing said so, here or as a notification
    // (the computer reports the interruption in its listing and on the job channel, once each).
    queue.listedPasses()
    assertWithMessage("the states of the request since the restart").that(queue.states(id))
      .doesNotContain(RequestState.NEEDS_ATTENTION)
    assertThat(queue.request(id).state).isNotEqualTo(RequestState.NEEDS_ATTENTION)
    assertWithMessage("the \"Needs attention\" notifications after the first interruption")
      .that(queue.notificationsTagged(AndroidNotifier.TAG_REQUEST)).isEmpty()

    // Interrupted again while analyzing: now the learner decides.
    queue.computer.progress(again, JobStage.PHONES, ANALYZED_PERCENT)
    queue.awaitRequest(id, "the re-run analyzing", drive = queue::syncNow) {
      it.state == RequestState.ANALYZING && it.jobId == again
    }
    restartAndReconnect()
    val attention = queue.awaitRequest(id, "the second interruption shown") { it.state == RequestState.NEEDS_ATTENTION }
    assertThat(attention.lastError?.code).isEqualTo(INTERRUPTED)
    assertThat(attention.jobId).isEqualTo(again)
    queue.awaitGroup(ATTENTION, queue.words(R.string.requests_group_attention))
    queue.awaitCard(id, queue.words(UiR.string.request_failure_interrupted_title))

    // Nothing more runs by itself: after two more passes the request still needs the learner and nothing was re-run.
    queue.listedPasses()
    assertThat(queue.request(id).state).isEqualTo(RequestState.NEEDS_ATTENTION)
    assertThat(queue.calls().count { it.method == "POST" && it.path == QueueRobot.rerunPath(again) }).isEqualTo(0)
    assertThat(queue.computer.jobs.map { it.id }).containsExactly(again)
    assertThat(queue.computer.job(again)?.status).isEqualTo(JobStatus.ERROR)
    queue.await("one \"Needs attention\" notification for the request") {
      queue.notificationsTagged(AndroidNotifier.TAG_REQUEST).map { it.tag } == listOf(AndroidNotifier.TAG_REQUEST + id.value)
    }
  }

  @Test
  fun aReRunTheRestartedComputerCannotTakeYetStaysTheOneReRunWhileListingsReportTheInterruptionAgain() {
    queue.allowNotifications()
    phono.launch()
    queue.pair()
    val id = queue.shareVideos(listOf(RETRIED_VIDEO to QueueRobot.bytes(VIDEO_BYTES, salt = 55))).single()
    val first = queue.awaitRequest(id, "the file accepted by the computer") { it.jobId != null }.jobId!!
    queue.computer.progress(first, JobStage.TRANSCRIBE, ANALYZED_PERCENT)
    queue.awaitRequest(id, "the file analyzing", drive = queue::syncNow) { it.state == RequestState.ANALYZING }
    queue.openRequests()

    // The computer restarts and, still starting, answers the phone's automatic re-run with a server error: the re-run
    // waits in the outbox for its retry.
    queue.recordStates(id)
    queue.computer.failNext(RERUN_ROUTE, SERVER_ERROR, code = "server_error", method = "POST")
    restartAndReconnect()
    queue.await("the re-run refused once by the computer still starting") {
      queue.calls().any { it.method == "POST" && it.path == QueueRobot.rerunPath(first) && it.status == SERVER_ERROR }
    }

    // Two more listings report the same interruption meanwhile: it is the one waiting for its re-run, not a second
    // interruption, so nothing says the request needs the learner.
    queue.listedPasses()
    assertWithMessage("the states of the request while its re-run waits").that(queue.states(id))
      .doesNotContain(RequestState.NEEDS_ATTENTION)
    assertThat(queue.request(id).jobId).isEqualTo(first)
    assertWithMessage("the \"Needs attention\" notifications while the re-run waits")
      .that(queue.notificationsTagged(AndroidNotifier.TAG_REQUEST)).isEmpty()

    // The retry's time comes (the first wait of the retry schedule), and the next pass sends the re-run once more: the
    // computer takes it, and its new job replaces the interrupted one.
    world.time.advanceBy(RetrySchedule.delayAfter(1))
    val again = queue.awaitRequest(id, "the re-run accepted at its retry", drive = queue::syncNow) {
      it.jobId != null && it.jobId != first
    }.jobId!!
    assertThat(queue.computer.job(again)?.rerunOf).isEqualTo(first)
    assertThat(queue.calls().filter { it.method == "POST" && it.path == QueueRobot.rerunPath(first) }.map { it.status })
      .containsExactly(SERVER_ERROR, CREATED).inOrder()
    assertThat(queue.computer.jobs.map { it.id }).containsExactly(again)
    queue.awaitRequest(id, "the re-run in line", drive = queue::syncNow) { it.state == RequestState.IN_LINE }
    queue.awaitCard(id, queue.words(UiR.string.request_state_in_line, RequestRowCopy.ordinal(1)))
    assertThat(queue.states(id)).doesNotContain(RequestState.NEEDS_ATTENTION)
    assertThat(queue.notificationsTagged(AndroidNotifier.TAG_REQUEST)).isEmpty()
  }

  /**
   * The computer process restarts and interrupts what it was analyzing. The phone loses the job channel ("Checking"),
   * then time passes until its next probe ([ConnectivityRules.RE_PROBE]), which finds the computer again.
   */
  private fun restartAndReconnect() {
    queue.computer.restart(interrupt = true)
    queue.awaitStatus("Checking once the computer restarted") { it !is ComputerStatus.Connected }
    world.time.advanceBy(ConnectivityRules.RE_PROBE)
  }

  private companion object {
    const val VIDEO = "Analyzing when it restarts.mp4"
    const val RETRIED_VIDEO = "Re-run after a retry.mp4"
    const val RERUN_ROUTE = "api/phone/jobs/*/rerun"
    const val SERVER_ERROR = 500
    const val VIDEO_BYTES = 48 * 1024
    const val ANALYZED_PERCENT = 40
    const val INTERRUPTED = "interrupted"
    const val ATTENTION = "ATTENTION"
    const val CREATED = 201
  }
}
