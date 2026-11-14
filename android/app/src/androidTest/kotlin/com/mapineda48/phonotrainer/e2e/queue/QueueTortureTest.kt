package com.mapineda48.phonotrainer.e2e.queue

import androidx.compose.ui.test.junit4.v2.createEmptyComposeRule
import com.mapineda48.phonotrainer.e2e.PhonoRobot
import dagger.hilt.android.testing.HiltAndroidRule
import javax.inject.Inject
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Before
import org.junit.Rule

/**
 * What every test of the queue torture suite shares (spec 7.12, the automated part of architecture 21.7; work-plan
 * WP-19 Covers QT-2 to QT-12, QT-14 and F-23-AC1): the global test set with every repository real, the Compose rule
 * over every activity of the app's process (the app, and the share sheet another app opens), and [queue], the suite's
 * robot. Welcome is done and the notification question already answered, so a share or "Add a clip" never stops on
 * it. Each test leaves no sheet, no activity and no message log behind.
 */
abstract class QueueTortureTest {
  @get:Rule(order = 0)
  val hilt = HiltAndroidRule(this)

  @get:Rule(order = 1)
  val compose = createEmptyComposeRule()

  @Inject lateinit var world: QueueWorld

  protected val phono = PhonoRobot(compose)
  protected lateinit var queue: QueueRobot

  @Before
  fun setUpQueue() {
    hilt.inject()
    queue = QueueRobot(compose, phono, world)
    runBlocking { world.settings.update { it.copy(welcomeDone = true, notificationsAsked = true) } }
  }

  @After
  fun tearDownQueue() {
    if (phono.isLaunched()) phono.scenario.close()
    if (::queue.isInitialized) queue.finish()
  }
}
