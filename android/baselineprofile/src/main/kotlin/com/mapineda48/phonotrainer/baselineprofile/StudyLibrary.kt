package com.mapineda48.phonotrainer.baselineprofile

import androidx.benchmark.macro.MacrobenchmarkScope

/**
 * The library every journey runs against (spec NFR-02: Home "with 20 clips"): the app paired with the host-side fake
 * computer of this run, as a learner pairs it (Welcome, Connect with the address typed and a code), and the fake
 * computer's [CLIPS] finished clips synced and on this phone.
 *
 * Macrobenchmark resets the app's compilation before it measures or records, and on API 34 and later, unless the adb
 * session is root, it does so by uninstalling and installing the app again, which clears its data; the reset runs
 * the block once more as a warm-up. So the library is made inside the measured scope, whenever the install is not the
 * one it was last made on ([afterInstall]); for the profile this also records the first launch (Welcome, Connect,
 * the first sync), the path every sideloaded install starts with.
 */
internal object StudyLibrary {
  /** NFR-02's library; build-logic's `HostComputerSetup.BASELINE_PROFILE` gives the fake computer as many. */
  const val CLIPS = 20

  /** The install times of the install the library was last made on. */
  private var madeOn: String? = null

  /**
   * Makes the library ready when the app was installed since it was last made (or never was, in this run), and leaves
   * the app on Home; otherwise does nothing, without starting the app.
   */
  fun MacrobenchmarkScope.afterInstall() {
    likeAPhone()
    val install = device.executeShellCommand("dumpsys package ${AppTags.APP}").lineSequence()
      .map(String::trim)
      .filter { it.startsWith("firstInstallTime=") || it.startsWith("lastUpdateTime=") }
      .joinToString(" ")
    check(install.isNotEmpty()) { "${AppTags.APP} is not installed" }
    if (install == madeOn) return
    prepare()
    madeOn = install
  }

  /**
   * The managed device drawing and animating as a phone does (architecture 21.7):
   * - its Automated Test Device image turns HWUI's drawing off (`debug.hwui.drawing_enabled`): frames are recorded but
   *   never rendered, so start-up would skip its real drawing cost and `dumpsys gfxinfo` would count no frame;
   * - the other suites run with animations off (`testOptions.animationsDisabled`, which has `am instrument` set the
   *   window, transition and animator scales to 0). `phonotrainer.android.baselineprofile` leaves them alone for this
   *   module, and a scale found at 0 is set to 1 here, so the feed's snap and the lesson sheet's slide run as a
   *   learner sees them.
   * Both are set for the run (the emulator is thrown away after it), and the app is stopped when one changed, so that
   * its next process draws and animates. What was found is printed to the test's log once.
   */
  private fun MacrobenchmarkScope.likeAPhone() {
    var changed = false
    val drawing = device.executeShellCommand("getprop $DRAWING").trim()
    if (drawing != "1") {
      device.executeShellCommand("setprop $DRAWING 1")
      check(device.executeShellCommand("getprop $DRAWING").trim() == "1") { "$DRAWING could not be set" }
      changed = true
    }
    val scales = ANIMATION_SCALES.associateWith { device.executeShellCommand("settings get global $it").trim() }
    for ((name, value) in scales) {
      // "null": never set, which is 1.
      if (value.toFloatOrNull() != 0f) continue
      device.executeShellCommand("settings put global $name 1")
      check(device.executeShellCommand("settings get global $name").trim().toFloatOrNull() == 1f) {
        "$name could not be set"
      }
      changed = true
    }
    if (!reported) {
      println("Device as found: $DRAWING=\"$drawing\", animation scales $scales")
      reported = true
    }
    if (changed) killProcess()
  }

  private const val DRAWING = "debug.hwui.drawing_enabled"
  private val ANIMATION_SCALES = listOf("window_animation_scale", "transition_animation_scale", "animator_duration_scale")
  private var reported = false

  /** Makes the library ready from whatever state the app is in, and leaves it on Home. */
  fun MacrobenchmarkScope.prepare() {
    val screen = screen()
    // The app asks for notifications after its first request; the system's dialog would cover it.
    device.executeShellCommand("pm grant ${AppTags.APP} android.permission.POST_NOTIFICATIONS")
    pressHome()
    startActivityAndWait(launchIntent())
    when (screen.firstOf(AppTags.HOME, AppTags.WELCOME, AppTags.CONNECT, timeoutMs = Screen.LAUNCH_TIMEOUT_MS)) {
      AppTags.WELCOME -> {
        screen.settled(AppTags.SKIP).click()
        pair(screen, HostComputer.computer())
      }
      AppTags.CONNECT -> pair(screen, HostComputer.computer())
    }
    awaitClipsOnPhone(screen)
    screen.find(AppTags.HOME_PAGE)
  }

  /**
   * On Connect's first run: the fake computer's address typed (discovery does not cross the emulator's network,
   * server-contract 12), a fresh code from the harness, and "Go to Home".
   */
  private fun pair(screen: Screen, computer: HostComputer.Computer) {
    screen.find(AppTags.CONNECT)
    screen.tap(AppTags.CONNECT_PAGE, AppTags.ENTER_ADDRESS)
    screen.type(AppTags.CONNECT_PAGE, AppTags.ADDRESS, computer.address)
    screen.tap(AppTags.CONNECT_PAGE, AppTags.CHECK)
    // The check is a hello at that address; once the computer answers it is selected and the code section opens.
    val code = screen.scrollTo(AppTags.CONNECT_PAGE, AppTags.CODE, Screen.PAIR_TIMEOUT_MS) {
      "the address check said \"${screen.words(AppTags.ADDRESS_RESULT)}\"" +
        if (screen.has(AppTags.NOT_ON_WIFI)) "; the app says the emulator is not on Wi-Fi" else ""
    }
    code.text = HostComputer.newPairingCode()
    screen.tap(AppTags.CONNECT_PAGE, AppTags.CONNECT_BUTTON)
    screen.scrollTo(AppTags.CONNECT_PAGE, AppTags.SUCCESS, Screen.PAIR_TIMEOUT_MS) {
      "the code said \"${screen.words(AppTags.CODE_ERROR)}\""
    }
    screen.tap(AppTags.CONNECT_PAGE, AppTags.SUCCESS_ACTION)
    screen.find(AppTags.HOME)
  }

  /**
   * Waits in the Library, filtered to "On this phone", until its count holds the one number [CLIPS]: the filtered list
   * is the whole catalogue ("20 clips", where a partial one reads "12 of 20 clips"), so every clip's study pack is
   * downloaded and verified. The Library opens from Home's "All clips" once the catalogue lists the clips; Back
   * returns to Home.
   */
  private fun awaitClipsOnPhone(screen: Screen) {
    screen.tap(AppTags.HOME_PAGE, AppTags.HOME_ALL_CLIPS, Screen.LIBRARY_TIMEOUT_MS)
    screen.find(AppTags.LIBRARY)
    // Compose reports a selected chip as checked (its `selected` semantics outside the Tab role); one tap selects it.
    val filter = screen.scrollTo(AppTags.LIBRARY_LIST, AppTags.LIBRARY_ON_PHONE, Screen.LIBRARY_TIMEOUT_MS)
    if (!filter.isChecked && !filter.isSelected) filter.click()
    screen.waitUntil("the \"On this phone\" filter selected") {
      screen.find(AppTags.LIBRARY_ON_PHONE).let { it.isChecked || it.isSelected }
    }
    screen.waitUntil(
      "all $CLIPS clips on this phone",
      Screen.LIBRARY_TIMEOUT_MS,
      seen = { screen.text(AppTags.LIBRARY_COUNT).orEmpty() },
    ) {
      numbers(screen.text(AppTags.LIBRARY_COUNT)) == listOf(CLIPS)
    }
    screen.device.pressBack()
  }
}
