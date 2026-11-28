package com.mapineda48.phonotrainer.e2e.queue

import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.connectivity.ConnectivityRules
import com.mapineda48.phonotrainer.core.domain.model.ComputerStatus
import com.mapineda48.phonotrainer.core.domain.model.JobId
import com.mapineda48.phonotrainer.core.domain.model.RequestState
import com.mapineda48.phonotrainer.core.notifications.AndroidNotifier
import com.mapineda48.phonotrainer.core.testing.computer.JobStage
import com.mapineda48.phonotrainer.core.testing.computer.JobStatus
import com.mapineda48.phonotrainer.core.ui.R as UiR
import com.mapineda48.phonotrainer.core.ui.component.RequestRowCopy
import dagger.hilt.android.testing.HiltAndroidTest
import org.junit.Test

/**
 * QT-12 (spec 7.12; 7.7 Retries: "one automatic re-run for each own interrupted job, in the original acceptance order";
 * architecture 8.6): three file requests are on the computer, one analyzing and two waiting in line behind it, when the
 * computer process restarts. All three are re-run once by themselves, in their original order, and no duplicate job
 * exists: each request has one job, which replaced its interrupted one. "By themselves" is what time does: the restart
 * closes the job channel, the phone checks again 5 s later (spec 7.5) and finds the computer; no "Sync now".
 *
 * The three jobs are made within one second, and the job channel's snapshot after the restart comes ordered by job id
 * (server-contract 7), so their ids are pinned to sort against their acceptance ([ID_ENDINGS]): a phone that re-ran
 * them in the snapshot's order would re-run the third first, whatever the fake computer's random stream gives.
 */
@HiltAndroidTest
class Qt12RestartWithALineTest : QueueTortureTest() {
  @Test
  fun anAnalyzingFileAndTwoInLineAreEachRerunOnceInTheirOrderWithNoDuplicateJob() {
    queue.allowNotifications()
    phono.launch()
    queue.pair()
    queue.computer.nextJobIdEndings(*ID_ENDINGS)
    val ids = queue.shareVideos(FILES.mapIndexed { index, name -> name to QueueRobot.bytes(FILE_BYTES, salt = 12 + index) })
    val accepted = queue.awaitQueue("the three files accepted by the computer") { list ->
      list.size == FILES.size && list.all { it.jobId != null }
    }
    val first = ids.map { id -> accepted.single { it.id == id }.jobId!! }
    assertWithMessage("the first jobs' ids, pinned to sort against their acceptance").that(first.map { it.value })
      .isInStrictOrder(reverseOrder<String>())

    // The first analyzing, the other two in line behind it.
    queue.computer.progress(first[0], JobStage.TRANSCRIBE, ANALYZED_PERCENT)
    queue.awaitQueue("one analyzing and two in line", drive = queue::syncNow) { list ->
      list.map { it.state } == listOf(RequestState.ANALYZING, RequestState.IN_LINE, RequestState.IN_LINE)
    }
    queue.openRequests()
    queue.awaitCard(ids[0], queue.words(UiR.string.request_state_analyzing, ANALYZED_PERCENT))
    queue.awaitCard(ids[1], queue.words(UiR.string.request_state_in_line, RequestRowCopy.ordinal(1)))
    queue.awaitCard(ids[2], queue.words(UiR.string.request_state_in_line, RequestRowCopy.ordinal(2)))

    // The computer restarts: all three are interrupted, and each is re-run once, by itself.
    val mark = queue.calls().size
    ids.forEach(queue::recordStates)
    queue.computer.restart(interrupt = true)
    queue.awaitStatus("Checking once the computer restarted") { it !is ComputerStatus.Connected }
    world.time.advanceBy(ConnectivityRules.RE_PROBE)
    val rerun = queue.awaitQueue("the three automatic re-runs accepted") { list ->
      list.size == FILES.size && list.all { it.jobId != null && it.jobId !in first }
    }
    val again = ids.map { id -> rerun.single { it.id == id }.jobId!! }

    // In their original order, each once.
    val reruns = queue.calls().drop(mark).filter { it.method == "POST" && it.path.endsWith("/rerun") && it.status == CREATED }
    assertThat(reruns.map { it.path }).containsExactlyElementsIn(first.map(QueueRobot::rerunPath)).inOrder()

    // No duplicate: three jobs on the computer, each the re-run of one interrupted job, each one request's.
    val jobs = queue.computer.jobs
    assertThat(jobs.map { it.id }).containsExactlyElementsIn(again)
    assertThat(again.map { queue.computer.job(it)?.rerunOf }).containsExactlyElementsIn(first).inOrder()
    assertThat(again.toSet()).hasSize(FILES.size)
    assertThat(jobs.all { it.status == JobStatus.QUEUED }).isTrue()

    // Nothing ever needed the learner: after two more passes, no request says so and nothing was notified.
    queue.listedPasses()
    ids.forEach { id ->
      assertWithMessage("the states of ${id.value} since the restart").that(queue.states(id))
        .doesNotContain(RequestState.NEEDS_ATTENTION)
    }
    assertThat(queue.queue().none { it.state == RequestState.NEEDS_ATTENTION }).isTrue()
    assertThat(queue.notificationsTagged(AndroidNotifier.TAG_REQUEST)).isEmpty()

    // The computer lines the re-runs up in that order, and the learner sees it.
    val expected: Map<JobId, Int> = again.withIndex().associate { (index, job) -> job to index + 1 }
    queue.awaitQueue("the re-runs in line in their original order", drive = queue::syncNow) { list ->
      list.all { it.state == RequestState.IN_LINE && it.progress?.queuePosition == expected[it.jobId] }
    }
    ids.forEachIndexed { index, id ->
      queue.awaitCard(id, queue.words(UiR.string.request_state_in_line, RequestRowCopy.ordinal(index + 1)))
    }
  }

  private companion object {
    val FILES = listOf("First in line.mp4", "Second in line.mp4", "Third in line.mp4")

    /** The first job's id ends highest, the third's lowest: the snapshot's order is the reverse of acceptance. */
    val ID_ENDINGS = arrayOf("ccc3", "bbb2", "aaa1")
    const val FILE_BYTES = 40 * 1024
    const val ANALYZED_PERCENT = 30
    const val CREATED = 201
  }
}
