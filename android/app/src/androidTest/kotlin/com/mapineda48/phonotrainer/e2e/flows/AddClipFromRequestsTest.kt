package com.mapineda48.phonotrainer.e2e.flows

import androidx.compose.ui.test.junit4.v2.createEmptyComposeRule
import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.domain.api.RequestRepository
import com.mapineda48.phonotrainer.core.domain.api.SettingsRepository
import com.mapineda48.phonotrainer.core.domain.model.RequestState
import com.mapineda48.phonotrainer.core.navigation.AddClipKey
import com.mapineda48.phonotrainer.core.navigation.RequestsKey
import com.mapineda48.phonotrainer.e2e.PhonoRobot
import com.mapineda48.phonotrainer.e2e.requests.RequestsRobot
import com.mapineda48.phonotrainer.feature.requests.RequestsTags
import dagger.hilt.android.testing.HiltAndroidRule
import dagger.hilt.android.testing.HiltAndroidTest
import javax.inject.Inject
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Before
import org.junit.Rule
import org.junit.Test

/**
 * "Add a clip" twice, the second time from Requests (spec F-19 and F-20 item 1; architecture 16.2): a link added from
 * Home's "Add a clip", then "See requests", then Requests' own "Add a clip" opens a new form with an empty link field,
 * and the second link is stored too. The phone is not paired, so both wait on it ("Add to queue").
 */
@HiltAndroidTest
class AddClipFromRequestsTest {
  @get:Rule(order = 0)
  val hilt = HiltAndroidRule(this)

  @get:Rule(order = 1)
  val compose = createEmptyComposeRule()

  @Inject lateinit var settings: SettingsRepository

  @Inject lateinit var queue: RequestRepository

  private val phono = PhonoRobot(compose)
  private lateinit var requests: RequestsRobot

  @Before
  fun setUp() {
    hilt.inject()
    requests = RequestsRobot(compose, phono, queue)
    runBlocking { settings.update { it.copy(welcomeDone = true, notificationsAsked = true) } }
    phono.launch()
  }

  @After
  fun tearDown() {
    if (phono.isLaunched()) phono.scenario.close()
  }

  @Test
  fun requestsOwnAddAClipOpensANewFormAfterSeeRequests() {
    requests.openAddClip()
    requests.type(FIRST)
    requests.submit()
    phono.waitForTag(RequestsTags.ADD_DONE)
    requests.tapScrolled(RequestsTags.ADD_SEE_REQUESTS)
    phono.assertShown(RequestsKey)

    phono.tap(RequestsTags.LINK_ADD)
    phono.assertShown(AddClipKey())
    requests.type(SECOND)
    assertThat(requests.linkText()).isEqualTo(SECOND)
    requests.submit()
    phono.waitForTag(RequestsTags.ADD_DONE)

    val stored = requests.awaitQueue { list -> list.size == 2 && list.all { it.state == RequestState.WAITING } }
    assertThat(stored.map { it.id }.toSet()).hasSize(2)
  }

  private companion object {
    const val FIRST = "https://youtu.be/flow1aaaaaa"
    const val SECOND = "https://youtu.be/flow2bbbbbb"
  }
}
