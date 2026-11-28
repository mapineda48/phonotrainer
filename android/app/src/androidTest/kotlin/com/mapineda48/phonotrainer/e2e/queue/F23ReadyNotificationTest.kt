package com.mapineda48.phonotrainer.e2e.queue

import android.app.Notification
import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.domain.model.RequestState
import com.mapineda48.phonotrainer.core.navigation.FeedStart
import com.mapineda48.phonotrainer.core.navigation.WatchKey
import com.mapineda48.phonotrainer.core.notifications.AndroidNotifier
import com.mapineda48.phonotrainer.core.notifications.R
import dagger.hilt.android.testing.HiltAndroidTest
import java.time.Duration
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.junit.Test

/**
 * F-23-AC1 and F-21-AC8 (spec F-23 and F-21, the background sync forced through the WorkManager test driver;
 * architecture 21.5): notifications are allowed, and a file request finishes on the computer while the app is closed
 * and the phone is on the home Wi-Fi. When the next background sync runs, the study pack is downloaded, "Last synced"
 * moves to that sync, one "Ready to watch" notification appears, and it opens that clip's feed.
 */
@HiltAndroidTest
class F23ReadyNotificationTest : QueueTortureTest() {
  @Test
  fun aFileFinishedWhileTheAppWasClosedNotifiesOnceAtTheNextBackgroundSyncAndOpensItsFeed() {
    queue.allowNotifications()
    queue.pair()
    val id = queue.shareVideos(listOf(VIDEO to QueueRobot.bytes(VIDEO_BYTES, salt = 23))).single()
    val job = queue.awaitRequest(id, "the file accepted by the computer") { it.jobId != null }.jobId!!

    // The app is closed: no screen of it is open, so it keeps no job channel to the computer.
    queue.await("the app closed, with no job channel") { !queue.share.sheetOpen() && queue.computer.openChannels == 0 }
    queue.computer.finishJob(job, title = TITLE)
    assertThat(queue.notificationsTagged(AndroidNotifier.TAG_CLIP)).isEmpty()
    val synced = checkNotNull(runBlocking { world.sync.lastSynced.first() }) { "the pairing's pass listed the library" }

    // The next background sync, one period later: WorkManager's periodic work, released by the test driver as the
    // system would run it.
    world.time.advanceBy(PERIOD)
    world.work.runEnqueued(periodic = true)
    queue.await("one \"Ready to watch\" notification") {
      queue.notificationsTagged(AndroidNotifier.TAG_CLIP).isNotEmpty()
    }
    val posted = queue.notificationsTagged(AndroidNotifier.TAG_CLIP)
    assertThat(posted).hasSize(1)
    assertThat(posted.single().tag).isEqualTo(AndroidNotifier.TAG_CLIP + job.value)
    assertThat(posted.single().notification.extras.getCharSequence(Notification.EXTRA_TITLE)?.toString())
      .isEqualTo(queue.words(R.string.notification_clip_ready_title, TITLE))
    assertThat(queue.onThisPhone(job)).isTrue()
    assertThat(queue.request(id).state).isEqualTo(RequestState.ON_PHONE)
    // F-21-AC8: "Last synced" is that background sync's listing, made one period after the one before it.
    queue.await("\"Last synced\" at the background sync") {
      runBlocking { world.sync.lastSynced.first() } == world.time.now
    }
    assertThat(world.time.now).isGreaterThan(synced)

    // Tapped, it opens that clip's feed.
    posted.single().notification.contentIntent.send()
    phono.assertShown(WatchKey(FeedStart.InOrder(job, firstSegment = null, fromStart = false)))
  }

  private companion object {
    const val VIDEO = "Market interview.mp4"
    const val VIDEO_BYTES = 48 * 1024
    const val TITLE = "Market interview"

    /** The periodic background sync's interval (F-21, `SyncWorkNames.PERIOD`). */
    val PERIOD: Duration = Duration.ofMinutes(15)
  }
}
