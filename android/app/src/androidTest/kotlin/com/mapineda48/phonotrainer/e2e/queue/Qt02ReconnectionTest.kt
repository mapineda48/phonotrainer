package com.mapineda48.phonotrainer.e2e.queue

import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.domain.model.RequestState
import com.mapineda48.phonotrainer.core.ui.R as UiR
import com.mapineda48.phonotrainer.core.ui.component.RequestRowCopy
import dagger.hilt.android.testing.HiltAndroidTest
import org.junit.Test

/**
 * QT-2 (spec 7.12; 7.7 Ordering and Sending): four requests made while the computer is out of reach (QT-1's three
 * links and one video, shared from another app) are sent once it is reachable again, the links first and in order,
 * then the video's upload, and the computer has exactly four new jobs.
 */
@HiltAndroidTest
class Qt02ReconnectionTest : QueueTortureTest() {
  @Test
  fun theLinksGoFirstInOrderThenTheVideoUploadsAndTheComputerHasExactlyFourNewJobs() {
    queue.pair()
    // The pairing's own sync pass is over before the computer goes out of reach: the second listed pass starts only once
    // the first (the pairing's pass, or one that folded into it) has ended, its reference fetch included. So the four
    // requests are made while it is unreachable, and the first pass to reach it again is one that starts after them.
    queue.listedPasses(2)
    queue.computerOutOfReach()

    // The video is shared first: its upload can only come after the links if the order of spec 7.7 holds.
    val bytes = QueueRobot.bytes(VIDEO_BYTES, salt = 2)
    val video = queue.shareVideos(listOf(VIDEO to bytes)).single()
    val links = LINKS.map { queue.shareLink(it) }
    val all = listOf(video) + links
    queue.awaitQueue("the four requests waiting on this phone in creation order") { list ->
      list.map { it.id } == all && list.all { it.state == RequestState.WAITING }
    }
    assertThat(queue.computer.jobs).isEmpty()

    phono.launch()
    queue.openRequests()
    all.forEach { queue.awaitCard(it, queue.words(UiR.string.request_state_waiting)) }

    // The computer is back: the phone's next probe finds it.
    val mark = queue.calls().size
    queue.computerBack()
    queue.awaitQueue("every request accepted by the computer") { list -> list.size == all.size && list.all { it.jobId != null } }

    // The computer received the three links before the video was declared, and has one job for each key.
    val calls = queue.calls().drop(mark)
    val linkPosts = calls.withIndex().filter { (_, call) -> call.method == "POST" && call.path == QueueRobot.LINKS_PATH }
    val declared = calls.indexOfFirst { it.method == "POST" && it.path == QueueRobot.UPLOADS_PATH }
    assertThat(linkPosts).hasSize(LINKS.size)
    assertThat(declared).isGreaterThan(linkPosts.maxOf { it.index })
    assertThat(queue.computer.jobs).hasSize(all.size)
    all.forEach { assertThat(queue.computer.jobsWithKey(it)).hasSize(1) }
    assertThat(queue.computer.jobsWithKey(video).single().sourceBytes).isEqualTo(bytes)

    // The computer lined them up as they arrived, the links first in creation order; the learner sees each place.
    val expected = mapOf(links[0] to 1, links[1] to 2, links[2] to 3, video to 4)
    queue.awaitQueue("the computer's line on this phone", drive = queue::syncNow) { list ->
      list.all { it.state == RequestState.IN_LINE && it.progress?.queuePosition == expected[it.id] }
    }
    expected.forEach { (id, place) ->
      queue.awaitCard(id, queue.words(UiR.string.request_state_in_line, RequestRowCopy.ordinal(place)))
    }
  }

  private companion object {
    const val VIDEO = "Street interview.mp4"
    const val VIDEO_BYTES = 96 * 1024
    val LINKS = listOf("https://youtu.be/qt02aaaaaaa", "https://youtu.be/qt02bbbbbbb", "https://youtu.be/qt02ccccccc")
  }
}
