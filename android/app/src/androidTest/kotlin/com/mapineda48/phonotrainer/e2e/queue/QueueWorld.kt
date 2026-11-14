package com.mapineda48.phonotrainer.e2e.queue

import com.mapineda48.phonotrainer.core.domain.api.ClipContentRepository
import com.mapineda48.phonotrainer.core.domain.api.ClipRepository
import com.mapineda48.phonotrainer.core.domain.api.ComputerStatusRepository
import com.mapineda48.phonotrainer.core.domain.api.RequestRepository
import com.mapineda48.phonotrainer.core.domain.api.SettingsRepository
import com.mapineda48.phonotrainer.core.domain.api.SyncController
import com.mapineda48.phonotrainer.core.domain.api.UserMessages
import com.mapineda48.phonotrainer.core.testing.computer.FakeComputer
import com.mapineda48.phonotrainer.core.testing.fake.connectivity.FakeNetworkMonitor
import com.mapineda48.phonotrainer.e2e.support.TestSeeder
import com.mapineda48.phonotrainer.e2e.support.TestTime
import com.mapineda48.phonotrainer.e2e.support.WorkDriver
import javax.inject.Inject

/**
 * What the queue torture suite touches of one test's app (architecture 21.5): the real repositories and sync engine,
 * and the global test set's seams, [computer] (this test's `FakeComputer` and its failure knobs), [network] (the
 * scripted Wi-Fi), [time] (the phone's clock and the computer's, moved together) and [work] (the WorkManager test
 * driver). Nothing here is a fake repository.
 */
class QueueWorld @Inject constructor(
  val computer: FakeComputer,
  val seeder: TestSeeder,
  val work: WorkDriver,
  val time: TestTime,
  val network: FakeNetworkMonitor,
  val status: ComputerStatusRepository,
  val sync: SyncController,
  val queue: RequestRepository,
  val clips: ClipRepository,
  val content: ClipContentRepository,
  val settings: SettingsRepository,
  val messages: UserMessages,
)
