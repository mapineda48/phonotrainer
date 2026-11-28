package com.mapineda48.phonotrainer.e2e.smoke

import androidx.test.platform.app.InstrumentationRegistry
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.domain.api.NotificationPermissionAsker
import com.mapineda48.phonotrainer.core.domain.api.Notifier
import com.mapineda48.phonotrainer.core.domain.model.NotificationPermission
import com.mapineda48.phonotrainer.e2e.support.TestNotifications
import dagger.hilt.android.testing.HiltAndroidRule
import dagger.hilt.android.testing.HiltAndroidTest
import javax.inject.Inject
import org.junit.Before
import org.junit.FixMethodOrder
import org.junit.Rule
import org.junit.Test
import org.junit.runners.MethodSorters

/**
 * No notification grant crosses tests (architecture 21.5): a test allows notifications, as the queue's F-23 and QT
 * tests and the smoke's notification tests do, and the next test of the same process starts with them never allowed,
 * so the app asks the F-23 question again, whichever classes ran before it. The two tests run in name order, the grant
 * first; that the second one runs at all shows the grant was taken back without ending the process.
 */
@HiltAndroidTest
@FixMethodOrder(MethodSorters.NAME_ASCENDING)
class NotificationIsolationTest {
  @get:Rule
  val hilt = HiltAndroidRule(this)

  @Inject lateinit var asker: NotificationPermissionAsker

  @Inject lateinit var notifier: Notifier

  private val context = InstrumentationRegistry.getInstrumentation().targetContext

  @Before
  fun setUp() = hilt.inject()

  @Test
  fun oneTestAllowsNotifications() {
    TestNotifications.allow(context)

    assertThat(TestNotifications.allowed(context)).isTrue()
  }

  @Test
  fun theNextTestStartsWithThemNeverAllowedAndTheQuestionAskedAgain() {
    assertWithMessage("notifications allowed at the start (take-back failure: ${TestNotifications.takeBackFailure})")
      .that(TestNotifications.allowed(context)).isFalse()
    assertThat(notifier.permissionState.value).isEqualTo(NotificationPermission.NOT_ASKED)
    assertThat(asker.shouldAsk.value).isTrue()
  }
}
