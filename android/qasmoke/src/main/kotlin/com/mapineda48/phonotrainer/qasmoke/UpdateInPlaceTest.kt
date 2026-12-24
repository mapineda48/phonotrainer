package com.mapineda48.phonotrainer.qasmoke

import android.content.Intent
import android.os.Build
import android.os.ParcelFileDescriptor
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.filters.SdkSuppress
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.Direction
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.UiObject2
import androidx.test.uiautomator.Until
import com.google.common.truth.Truth.assertThat
import java.io.File
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/**
 * X-AC7 on the managed emulator, black box: version N of the `qa` APK (the one the managed device was given) is used,
 * version N+1 of the same tree, signed with the same debug key, is installed over it with `pm install -r`, and what
 * the learner left in N is still there in N+1: the end of the first run (Welcome and Connect) and a setting
 * (DataStore), and a waiting request (the device queue's Room database).
 *
 * Version N+1 travels in this test APK as an asset, put there by `-Pphonotrainer.updateApk=<path>` (build-logic
 * `UpdateApkAsset`); without it the runner leaves this test out (`notClass`, `phonotrainer.android.test`). The steps
 * (android/README.md, "Version N and N+1"):
 * ```
 * ./gradlew :app:stageQaApk -Pphonotrainer.versionCode=2 -Pphonotrainer.versionName=0.1.0-update
 * ./gradlew :qasmoke:pixel9Api36QaAndroidTest -Pphonotrainer.updateApk=app/build/outputs/apk-versions/<that APK> \
 *   -Pandroid.testInstrumentationRunnerArguments.class=com.mapineda48.phonotrainer.qasmoke.UpdateInPlaceTest
 * ```
 * Downloaded clips need a paired computer; on the emulator that is the host-side fake computer, which WP-25's update
 * test uses (work-plan WP-25, X-AC7 on the emulator and the phone).
 *
 * Nothing of the app is on this APK's classpath: its screens are found by the test tags the shell exposes as resource
 * ids, and the one dialog button without a tag by the app's own string resource.
 */
// The shell's stdin carries the APK to the package manager: UiAutomation.executeShellCommandRw is API 31.
@SdkSuppress(minSdkVersion = Build.VERSION_CODES.S)
@RunWith(AndroidJUnit4::class)
class UpdateInPlaceTest {
  private val instrumentation = InstrumentationRegistry.getInstrumentation()
  private val device = UiDevice.getInstance(instrumentation)
  private val context = instrumentation.context
  private val packages = context.packageManager

  private lateinit var update: File

  @Before
  fun versionNPlusOneIsInThisApk() {
    val assets = context.assets.list(ASSET_DIRECTORY).orEmpty()
    assumeTrue("Run with -Pphonotrainer.updateApk=<the staged N+1 qa APK> (android/README.md)", ASSET_NAME in assets)
    update = File(context.cacheDir, ASSET_NAME)
    context.assets.open("$ASSET_DIRECTORY/$ASSET_NAME").use { input -> update.outputStream().use { input.copyTo(it) } }
  }

  @Test
  fun versionNPlusOneInstalledOverNKeepsTheFirstRunASettingAndAWaitingRequest() {
    val next = checkNotNull(packages.getPackageArchiveInfo(update.path, 0)) { "the update asset is not an APK" }
    assertThat(next.packageName).isEqualTo(APP)
    val before = packages.getPackageInfo(APP, 0)
    assertThat(next.longVersionCode).isGreaterThan(before.longVersionCode)

    // Version N: a first launch (the Welcome skipped, Connect's first run left with "Not now"), a palette chosen, and
    // a link shared while no computer is paired.
    device.executeShellCommand("pm clear $APP")
    device.pressHome()
    launch()
    clickWhenShown(SKIP)
    click(find(CONNECT_PAGE, CONNECT_NOT_NOW))
    awaitShown(HOME_SETTINGS)
    choosePalette()
    shareLink()

    // Version N+1 over it: an update (same first install), not a new install.
    install(update)
    val after = packages.getPackageInfo(APP, 0)
    assertThat(after.longVersionCode).isEqualTo(next.longVersionCode)
    assertThat(after.versionName).isEqualTo(next.versionName)
    assertThat(after.firstInstallTime).isEqualTo(before.firstInstallTime)
    assertThat(after.lastUpdateTime).isGreaterThan(before.lastUpdateTime)

    // The end of the first run survived (DataStore): the app opens on Home, with neither the Welcome nor Connect.
    device.pressHome()
    launch()
    awaitShown(HOME_SETTINGS)
    assertThat(device.hasObject(By.res(SKIP))).isFalse()
    assertThat(device.hasObject(By.res(CONNECT_PAGE))).isFalse()

    // The palette survived (DataStore); the page shows the stored choice once the settings store has answered.
    openSettings()
    assertThat(find(SETTINGS_PAGE, PALETTE_CVD).wait(Until.checked(true), UI_TIMEOUT_MS)).isTrue()
    assertThat(find(SETTINGS_PAGE, PALETTE_STANDARD).isChecked).isFalse()

    // The waiting request survived (Room): the same link shared again is found as a duplicate.
    share()
    awaitShown(SHARE_OPEN_IT)
    device.pressBack()
    assertThat(device.wait(Until.gone(By.res(SHARE_SHEET)), UI_TIMEOUT_MS)).isTrue()
  }

  // -----------------------------------------------------------------------------------------------------------------

  private fun launch() {
    val intent = checkNotNull(packages.getLaunchIntentForPackage(APP)) { "$APP has no launcher activity" }
    context.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK))
    assertThat(device.wait(Until.hasObject(By.pkg(APP).depth(0)), LAUNCH_TIMEOUT_MS)).isTrue()
  }

  private fun openSettings() {
    clickWhenShown(HOME_SETTINGS)
    awaitShown(SETTINGS_PAGE)
  }

  /** Settings > Colors > "Color-vision friendly", which the settings store keeps. */
  private fun choosePalette() {
    openSettings()
    val card = find(SETTINGS_PAGE, PALETTE_CVD)
    click(card)
    assertThat(card.wait(Until.checked(true), UI_TIMEOUT_MS)).isTrue()
    device.pressBack()
    awaitShown(HOME_SETTINGS)
  }

  /** Another app shares [LINK]; "Add to queue" keeps it on the phone, waiting for a computer. */
  private fun shareLink() {
    share()
    clickWhenShown(SHARE_PRIMARY)
    // The first request of an install asks about notifications; "Not now" (the app's string) answers it.
    val notNow = appString("share_not_now")
    device.wait(Until.findObject(By.text(notNow)), QUESTION_TIMEOUT_MS)?.let(::click)
    assertThat(device.wait(Until.gone(By.res(SHARE_SHEET)), UI_TIMEOUT_MS)).isTrue()
  }

  private fun share() {
    val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, LINK).setPackage(APP)
    context.startActivity(send.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    awaitShown(SHARE_SHEET, LAUNCH_TIMEOUT_MS)
  }

  /** `pm install -r` with the APK on the shell's stdin; returns once the package manager says "Success". */
  private fun install(apk: File) {
    val (output, input) = instrumentation.uiAutomation.executeShellCommandRw("pm install -r -S ${apk.length()}")
    ParcelFileDescriptor.AutoCloseOutputStream(input).use { stdin -> apk.inputStream().use { it.copyTo(stdin) } }
    val result = ParcelFileDescriptor.AutoCloseInputStream(output).use { it.readBytes().decodeToString() }
    assertThat(result.trim()).isEqualTo("Success")
  }

  /** Waits until the node tagged [res] is on screen; the failure lists the tags that are. */
  private fun awaitShown(res: String, timeoutMs: Long = UI_TIMEOUT_MS): UiObject2 =
    device.wait(Until.findObject(By.res(res)), timeoutMs) ?: throw AssertionError("$res is not on screen; ${onScreen()}")

  private fun clickWhenShown(res: String) = click(awaitShown(res))

  /** Clicks [node]; each caller then waits for the click's visible effect. */
  private fun click(node: UiObject2) = node.click()

  /** The node [res] inside the scrolling list [list], scrolled into view. */
  private fun find(list: String, res: String): UiObject2 {
    val container = awaitShown(list)
    val node = container.findObject(By.res(res)) ?: container.scrollUntil(Direction.DOWN, Until.findObject(By.res(res)))
    return node ?: throw AssertionError("$res is not in $list; ${onScreen()}")
  }

  /** The test tags on screen now, for a failure's message. */
  private fun onScreen(): String {
    val tags = device.findObjects(By.pkg(APP)).mapNotNull { it.resourceName }.filter { '.' in it }.distinct()
    return "on screen: ${tags.joinToString().ifEmpty { "no tagged node of $APP" }} (top: ${device.currentPackageName})"
  }

  /** One of the app's strings, read from its own resources (names survive R8's resource shrinking). */
  private fun appString(name: String): String {
    val resources = packages.getResourcesForApplication(APP)
    val id = resources.getIdentifier(name, "string", APP)
    check(id != 0) { "$APP has no string $name" }
    return resources.getString(id)
  }

  private companion object {
    const val APP = "com.mapineda48.phonotrainer"
    const val ASSET_DIRECTORY = "update"
    const val ASSET_NAME = "phonotrainer-update.apk"

    /** A link of a site the app does not name, under a domain reserved for examples; no computer is paired. */
    const val LINK = "https://example.org/talks/42"

    // The app's test tags, exposed as resource ids (`OnboardingTags`, `ConnectTags`, `HomeTags`, `SettingsTags`,
    // `ShareTags`); they are part of the test contract (work-plan 2.6).
    const val SKIP = "onboarding.welcome.skip"
    const val CONNECT_PAGE = "connect.connect.page"
    const val CONNECT_NOT_NOW = "connect.connect.notNow"
    const val HOME_SETTINGS = "home.home.settings"
    const val SETTINGS_PAGE = "settings.settings.page"
    const val PALETTE_STANDARD = "settings.settings.colors.standard"
    const val PALETTE_CVD = "settings.settings.colors.cvd"
    const val SHARE_SHEET = "share.sheet.sheet"
    const val SHARE_PRIMARY = "share.sheet.primary"
    const val SHARE_OPEN_IT = "share.sheet.openIt"

    const val LAUNCH_TIMEOUT_MS = 20_000L
    const val UI_TIMEOUT_MS = 10_000L
    const val QUESTION_TIMEOUT_MS = 5_000L
  }
}
