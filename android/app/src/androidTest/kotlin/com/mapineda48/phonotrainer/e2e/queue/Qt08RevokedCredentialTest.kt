package com.mapineda48.phonotrainer.e2e.queue

import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.domain.model.ComputerStatus
import com.mapineda48.phonotrainer.core.domain.model.RequestId
import com.mapineda48.phonotrainer.core.domain.model.RequestState
import com.mapineda48.phonotrainer.core.ui.R as UiR
import com.mapineda48.phonotrainer.feature.requests.R
import dagger.hilt.android.testing.HiltAndroidTest
import org.junit.Test

/**
 * QT-8 (spec 7.12; 7.5 "Connect again"; 7.7 Retries, "Credential rejected": blocking; architecture 8.4, the derived
 * queue pause, and 8.5): the computer revokes this phone. When it answers with the credential-rejected code, the queue
 * pauses with "Connect again" and no request is lost or marked failed: the waiting one keeps waiting, the one the
 * computer already has keeps its place, and nothing reaches the computer. The phone hears it at a probe (the app comes
 * back on Wi-Fi), or from the computer's answer to a link's send or to a file's upload while the job channel still
 * proves the computer.
 */
@HiltAndroidTest
class Qt08RevokedCredentialTest : QueueTortureTest() {
  @Test
  fun aRevokedPhoneFindsOutAtItsNextProbeAndTheQueuePausesWithNothingLostOrFailed() {
    phono.launch()
    queue.pair()
    val sent = queue.addLink(SENT)
    queue.awaitRequest(sent, "the first link accepted") { it.state == RequestState.IN_LINE }

    // Off Wi-Fi, the learner adds another link; meanwhile the computer revokes this phone.
    queue.offline()
    val waiting = queue.addLink(WAITING)
    queue.computer.revokeDevice()

    // Back on Wi-Fi, the probe hears that this phone is revoked (`hello` proves the computer and says so).
    queue.backOnWifi()
    queue.awaitStatus("Connect again") { it == ComputerStatus.ConnectAgain }
    assertPausedWithNothingLost(sent, waiting)

    // The learner asks for two more passes: each stops at its probe, the queue stays paused, and nothing new reaches
    // the computer (no send, no listing).
    val before = queue.calls().size
    queue.probedPasses()
    assertThat(queue.status()).isEqualTo(ComputerStatus.ConnectAgain)
    val after = queue.calls().drop(before)
    assertThat(after.filter { it.method == "POST" }).isEmpty()
    assertThat(after.filter { it.path == QueueRobot.LIBRARY_PATH }).isEmpty()
    assertPausedWithNothingLost(sent, waiting)
  }

  @Test
  fun aCredentialRejectedWhileSendingPausesTheQueueWithConnectAgain() {
    phono.launch()
    queue.pair()
    val sent = queue.addLink(SENT)
    queue.awaitRequest(sent, "the first link accepted") { it.state == RequestState.IN_LINE }

    // The passes the first job's channel event asked for are over (a listing made after the revocation would hear it
    // first). Then the computer revokes this phone as the learner taps "Analyze", while the job channel proves the
    // computer: the link's send is what gets the code.
    queue.listedPasses()
    var mark = 0
    val waiting = queue.addLink(WAITING) {
      queue.computer.revokeDevice()
      mark = queue.calls().size
    }
    queue.await("the computer answering the link with the credential-rejected code") {
      queue.calls().drop(mark).any { it.method == "POST" && it.path == QueueRobot.LINKS_PATH && it.status == UNAUTHORIZED }
    }
    queue.awaitStatus("Connect again once the computer rejected the credential") { it == ComputerStatus.ConnectAgain }
    assertPausedWithNothingLost(sent, waiting)
  }

  @Test
  fun aFileRefusedWithTheCredentialRejectedWhileTheChannelIsOpenPausesTheQueueWithConnectAgain() {
    phono.launch()
    queue.pair()
    val sent = queue.addLink(SENT)
    queue.awaitRequest(sent, "the first link accepted") { it.state == RequestState.IN_LINE }

    // A shared file: the pass that its copy asks for lists the library, then schedules its upload. The computer revokes
    // this phone as the upload is declared, while the job channel proves the computer, so the upload is the first
    // call to get the code (a revocation before the share would be heard by that listing).
    queue.listedPasses()
    queue.computer.revokeDeviceOn(QueueRobot.UPLOADS_PATH, method = "POST")
    val mark = queue.calls().size
    val waiting = queue.shareVideos(listOf(FILE to QueueRobot.bytes(FILE_BYTES, salt = 8))).single()
    queue.await("the computer answering the file's upload with the credential-rejected code") {
      queue.calls().drop(mark).any {
        it.method == "POST" && it.path == QueueRobot.UPLOADS_PATH && it.status == UNAUTHORIZED
      }
    }
    val since = queue.calls().drop(mark)
    val refused = since.indexOfFirst { it.status == UNAUTHORIZED }
    assertWithMessage("the first call to meet the revocation").that(since[refused].let { "${it.method} ${it.path}" })
      .isEqualTo("POST ${QueueRobot.UPLOADS_PATH}")
    assertWithMessage("a listing answered before the upload").that(
      since.take(refused).any { it.method == "GET" && it.path == QueueRobot.LIBRARY_PATH && it.status == OK },
    ).isTrue()

    queue.awaitStatus("Connect again once the computer rejected the file's upload") {
      it == ComputerStatus.ConnectAgain
    }
    queue.openRequests()
    assertPausedWithNothingLost(sent, waiting)
  }

  /** "Connect again" in Requests, the sent request in its place, the waiting one waiting: nothing failed or lost. */
  private fun assertPausedWithNothingLost(sent: RequestId, waiting: RequestId) {
    queue.awaitLine(queue.words(R.string.requests_line_connect_again))
    queue.awaitPaused(queue.words(R.string.requests_paused_connect_again))
    val list = queue.queue()
    assertThat(list.map { it.id }).containsExactly(sent, waiting).inOrder()
    assertThat(list.none { it.state == RequestState.NEEDS_ATTENTION || it.lastError != null }).isTrue()
    assertThat(queue.request(sent).state).isEqualTo(RequestState.IN_LINE)
    val kept = queue.request(waiting)
    assertThat(kept.state).isEqualTo(RequestState.WAITING)
    assertThat(kept.waiting?.attempts ?: 0).isEqualTo(0)
    assertThat(queue.computer.jobsWithKey(waiting)).isEmpty()
    assertThat(queue.computer.jobs).hasSize(1)
    queue.awaitCard(waiting, queue.words(UiR.string.request_state_waiting))
  }

  private companion object {
    const val SENT = "https://youtu.be/qt08sent000"
    const val WAITING = "https://youtu.be/qt08waiting"
    const val FILE = "Refused upload.mp4"
    const val FILE_BYTES = 40 * 1024
    const val UNAUTHORIZED = 401
    const val OK = 200
  }
}
