package com.mapineda48.phonotrainer.e2e.queue

import android.app.Notification
import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.domain.model.RequestState
import com.mapineda48.phonotrainer.core.navigation.FeedStart
import com.mapineda48.phonotrainer.core.navigation.WatchKey
import com.mapineda48.phonotrainer.core.notifications.AndroidNotifier
import com.mapineda48.phonotrainer.core.notifications.R
import dagger.hilt.android.testing.HiltAndroidTest
import org.junit.Test

/**
 * F-23-AC1 (spec F-23, with F-21's background sync forced through the WorkManager test driver; architecture 21.5):
 * notifications are allowed, and a file request finishes on the computer while the app is closed and the phone is on
 * the home Wi-Fi. When the next background sync runs, one "Ready to watch" notification appears, and it opens that
 * clip's feed.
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

    // The next background sync: WorkManager's periodic work, released by the test driver as the system would run it.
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

    // Tapped, it opens that clip's feed.
    posted.single().notification.contentIntent.send()
    phono.assertShown(WatchKey(FeedStart.InOrder(job, firstSegment = null, fromStart = false)))
  }

  private companion object {
    const val VIDEO = "Market interview.mp4"
    const val VIDEO_BYTES = 48 * 1024
    const val TITLE = "Market interview"
  }
}
