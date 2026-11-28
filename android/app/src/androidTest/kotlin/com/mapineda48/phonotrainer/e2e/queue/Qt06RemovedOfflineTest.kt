package com.mapineda48.phonotrainer.e2e.queue

import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.domain.model.RequestAction
import com.mapineda48.phonotrainer.core.domain.model.RequestState
import com.mapineda48.phonotrainer.core.ui.R as UiR
import com.mapineda48.phonotrainer.core.ui.component.RequestRowCopy
import com.mapineda48.phonotrainer.feature.requests.R
import com.mapineda48.phonotrainer.feature.requests.RequestsTags
import dagger.hilt.android.testing.HiltAndroidTest
import org.junit.Test

/**
 * QT-6 (spec 7.12; 7.7 Cancellation, "Waiting → removed at once"; architecture 8.4: the sender re-reads a row before it
 * sends): the learner removes a waiting request while the phone is offline, and it is never sent later. A second
 * request, kept, shows that the phone did send what still waited once it was back.
 */
@HiltAndroidTest
class Qt06RemovedOfflineTest : QueueTortureTest() {
  @Test
  fun aWaitingRequestRemovedOfflineIsNeverSentLater() {
    phono.launch()
    queue.pair()
    queue.offline()
    val removed = queue.addLink(REMOVED)
    val kept = queue.addLink(KEPT)
    queue.awaitLine(queue.words(R.string.requests_line_offline))
    queue.awaitCard(removed, queue.words(UiR.string.request_state_waiting))

    // "Remove", then the confirmation: gone from this phone at once.
    queue.tapOnCard(removed, RequestAction.REMOVE)
    queue.awaitDialog(RequestsTags.REMOVE_DIALOG, R.string.requests_remove_body_link)
    queue.confirmRemove()
    queue.awaitQueue("only the kept request left") { list -> list.map { it.id } == listOf(kept) }
    queue.awaitNoCard(removed)

    // Back on Wi-Fi: what still waits is sent, and the removed request never is.
    queue.backOnWifi()
    queue.awaitRequest(kept, "the kept link sent") { it.jobId != null }
    queue.listedPasses()
    assertThat(queue.computer.jobsWithKey(removed)).isEmpty()
    assertThat(queue.computer.jobsWithKey(kept)).hasSize(1)
    assertThat(queue.computer.jobs).hasSize(1)
    assertThat(queue.calls().count { it.method == "POST" && it.path == QueueRobot.LINKS_PATH }).isEqualTo(1)
    assertThat(queue.queue().map { it.id }).containsExactly(kept)
    assertThat(queue.request(kept).state).isEqualTo(RequestState.IN_LINE)
    queue.awaitNoCard(removed)
    queue.awaitCard(kept, queue.words(UiR.string.request_state_in_line, RequestRowCopy.ordinal(1)))
  }

  private companion object {
    const val REMOVED = "https://youtu.be/qt06removed"
    const val KEPT = "https://youtu.be/qt06kept000"
  }
}
