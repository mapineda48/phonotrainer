package com.mapineda48.phonotrainer.e2e.queue

import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.R as AppR
import com.mapineda48.phonotrainer.core.domain.model.ClipOrigin
import com.mapineda48.phonotrainer.core.domain.model.UserMessageKind
import com.mapineda48.phonotrainer.core.ui.R as UiR
import com.mapineda48.phonotrainer.e2e.library.LibraryRobot
import dagger.hilt.android.testing.HiltAndroidTest
import kotlinx.coroutines.runBlocking
import org.junit.Test

/**
 * QT-14 (spec 7.12; 7.9 "The computer switches to another library": nothing is deleted, the clips are tagged "From
 * another library", one notice): the computer starts using another workspace. Sync passes list the new library, no clip
 * leaves this phone, each says where it comes from, and the library notice shows once.
 */
@HiltAndroidTest
class Qt14LibrarySwitchTest : QueueTortureTest() {
  private val library by lazy { LibraryRobot(compose, phono) }

  @Test
  fun aNewLibraryOnTheComputerDeletesNoClipAndShowsTheLibraryNoticeOnce() {
    phono.launch()
    val clips = runBlocking { world.seeder.seedLibrary(*CLIPS, video = false) }
    val before = queue.computer.libraryId
    queue.recordMessages()

    // The computer switches workspace: a new library id, without the old jobs.
    queue.computer.changeLibraryId()
    assertThat(queue.computer.libraryId).isNotEqualTo(before)
    queue.listedPasses()
    queue.awaitNotice(queue.words(AppR.string.message_library_changed))
    queue.dismissNotices()

    // Another listing of the new library still deletes nothing, and the notice is not shown again: the learner dismissed
    // it, so a second one would be the next notice, not one waiting behind it.
    queue.listedPasses()
    queue.dismissNotices()
    assertThat(queue.messages(UserMessageKind.LIBRARY_CHANGED)).isEqualTo(1)
    assertThat(queue.messages(UserMessageKind.CLIPS_REMOVED)).isEqualTo(0)
    assertThat(queue.clips().map { it.id }).containsExactlyElementsIn(clips)
    clips.forEach { id ->
      assertThat(queue.onThisPhone(id)).isTrue()
      assertThat(queue.clip(id)?.origin).isEqualTo(ClipOrigin.OTHER_LIBRARY)
    }
    library.open()
    library.awaitTotal(clips.size)
    clips.forEach { id ->
      library.scrollTo(id)
      queue.awaitRow(id, queue.words(UiR.string.clip_origin_other_library))
    }
  }

  private companion object {
    val CLIPS = arrayOf("Ordering coffee", "At the station")
  }
}
