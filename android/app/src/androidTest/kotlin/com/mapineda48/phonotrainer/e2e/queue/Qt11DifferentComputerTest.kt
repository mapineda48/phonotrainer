package com.mapineda48.phonotrainer.e2e.queue

import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.domain.model.ComputerStatus
import com.mapineda48.phonotrainer.core.domain.model.RequestState
import com.mapineda48.phonotrainer.core.ui.R as UiR
import com.mapineda48.phonotrainer.e2e.library.LibraryRobot
import com.mapineda48.phonotrainer.feature.requests.R
import dagger.hilt.android.testing.HiltAndroidTest
import kotlinx.coroutines.runBlocking
import org.junit.Test

/**
 * QT-11 (spec 7.12; 7.4 and 7.9: a listing from a different server id, or an address without a valid proof of identity,
 * deletes nothing and sends nothing; F-21-AC5): another computer answers at the stored address. The phone says "A
 * different computer answered", keeps every clip and the waiting request, and sends that computer nothing: no signed
 * request, no link, no listing.
 */
@HiltAndroidTest
class Qt11DifferentComputerTest : QueueTortureTest() {
  private val library by lazy { LibraryRobot(compose, phono) }

  @Test
  fun aDifferentComputerAtTheStoredAddressGetsNothingAndNothingIsDeleted() {
    phono.launch()
    val clips = runBlocking { world.seeder.seedLibrary(*CLIPS, video = false) }
    queue.offline()
    val waiting = queue.addLink(LINK)

    // Another computer at the address: a new server id, which does not know this phone.
    queue.computer.changeServerId()
    val mark = queue.calls().size
    queue.backOnWifi()
    queue.awaitStatus("A different computer answered") { it is ComputerStatus.DifferentComputer }
    // Two more passes, each stopped at its probe: they send that computer nothing either.
    queue.probedPasses()
    assertThat(queue.status()).isInstanceOf(ComputerStatus.DifferentComputer::class.java)

    // Requests says so, with the queue paused and the link still waiting.
    queue.awaitLine(queue.words(R.string.requests_line_different))
    queue.awaitPaused(queue.words(R.string.requests_paused_details))
    queue.awaitCard(waiting, queue.words(UiR.string.request_state_waiting))
    val kept = queue.request(waiting)
    assertThat(kept.state).isEqualTo(RequestState.WAITING)
    assertThat(kept.lastError).isNull()

    // That computer received no signed request: no link, no listing, nothing that needs this phone's key.
    val after = queue.calls().drop(mark)
    assertThat(after.filter { it.hadAuthorization }).isEmpty()
    assertThat(after.filter { it.method != "GET" }).isEmpty()
    assertThat(after.map { it.path }.toSet()).containsNoneOf(QueueRobot.LIBRARY_PATH, QueueRobot.LINKS_PATH)
    assertThat(queue.computer.jobsWithKey(waiting)).isEmpty()

    // Nothing is deleted on this phone.
    assertThat(queue.clips().map { it.id }).containsExactlyElementsIn(clips)
    clips.forEach { assertThat(queue.onThisPhone(it)).isTrue() }
    library.open()
    library.awaitTotal(clips.size)
    clips.forEach { library.scrollTo(it) }
  }

  private companion object {
    val CLIPS = arrayOf("Ordering coffee", "At the station")
    const val LINK = "https://youtu.be/qt11waiting"
  }
}
