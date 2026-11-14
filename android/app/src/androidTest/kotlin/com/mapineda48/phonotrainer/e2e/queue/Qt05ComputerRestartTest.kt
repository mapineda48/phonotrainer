package com.mapineda48.phonotrainer.e2e.queue

import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.domain.model.RequestState
import com.mapineda48.phonotrainer.core.notifications.AndroidNotifier
import com.mapineda48.phonotrainer.core.testing.computer.JobStage
import com.mapineda48.phonotrainer.core.testing.computer.JobStatus
import com.mapineda48.phonotrainer.core.ui.R as UiR
import com.mapineda48.phonotrainer.feature.requests.R
import dagger.hilt.android.testing.HiltAndroidTest
import org.junit.Test

/**
 * QT-5 (spec 7.12; 7.7 Retries, "Job interrupted by a computer restart"; architecture 8.6): a file request is being
 * analyzed when the computer process restarts. The phone re-runs it once by itself (the computer's new job replaces the
 * interrupted one) and says nothing needs the learner, neither in Requests nor as a notification; interrupted again,
 * it shows "Needs your attention", notified once, and nothing more is re-run.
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
    queue.computer.restart(interrupt = true)
    val again = queue.awaitRequest(id, "the automatic re-run accepted", drive = queue::syncNow) {
      it.jobId != null && it.jobId != first
    }.jobId!!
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
    queue.computer.restart(interrupt = true)
    val attention = queue.awaitRequest(id, "the second interruption shown", drive = queue::syncNow) {
      it.state == RequestState.NEEDS_ATTENTION
    }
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

  private companion object {
    const val VIDEO = "Analyzing when it restarts.mp4"
    const val VIDEO_BYTES = 48 * 1024
    const val ANALYZED_PERCENT = 40
    const val INTERRUPTED = "interrupted"
    const val ATTENTION = "ATTENTION"
    const val CREATED = 201
  }
}
