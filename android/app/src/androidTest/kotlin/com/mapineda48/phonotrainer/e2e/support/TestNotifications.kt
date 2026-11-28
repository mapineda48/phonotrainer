package com.mapineda48.phonotrainer.e2e.support

import android.content.Context
import android.content.pm.PackageManager
import android.os.Process
import androidx.test.platform.app.InstrumentationRegistry

/**
 * Android 13's notification permission in the end-to-end run (architecture 21.5). The system, not this process, keeps
 * a runtime permission, so a test that allows notifications (the queue's F-23 and QT tests, the smoke's notification
 * tests, a share test) would leave them allowed for every later class of the run, and whether the F-23 question is
 * asked would depend on the order of the classes. A permission cannot be taken back the public way without ending the
 * app's process, which runs this test: `PerTestIsolation` calls [takeBack] before every test, through the platform's
 * own test API that revokes it without that, so every test starts as a fresh install does, never allowed.
 */
object TestNotifications {
  /** The runtime permission, written out so no newer-API constant is inlined. */
  const val PERMISSION: String = "android.permission.POST_NOTIFICATIONS"

  /**
   * Why the last [takeBack] failed, or null: a test that needs notifications never allowed names it in its failure
   * ([assertNeverAllowed]); every other test runs on.
   */
  @Volatile
  var takeBackFailure: Throwable? = null
    private set

  private val instrumentation get() = InstrumentationRegistry.getInstrumentation()

  /** Whether notifications are allowed for the app. */
  fun allowed(context: Context): Boolean = context.checkSelfPermission(PERMISSION) == PackageManager.PERMISSION_GRANTED

  /** Allows notifications, as the learner does in the system's dialog; [takeBack] undoes it before the next test. */
  fun allow(context: Context) {
    instrumentation.uiAutomation.grantRuntimePermission(context.packageName, PERMISSION)
    check(allowed(context)) { "notifications are still not allowed after the grant" }
  }

  /**
   * Takes back a grant of an earlier test without ending the process: `PermissionManager`'s
   * `revokePostNotificationPermissionWithoutKillForTest` (a test API of Android 13 and later, for exactly this: an
   * instrumentation in the app's own process that allowed notifications), under the shell's two permissions it
   * needs. A failure is kept in [takeBackFailure], never thrown: a listener that throws leaves the run.
   */
  fun takeBack(context: Context) {
    takeBackFailure = null
    if (!allowed(context)) return
    val automation = instrumentation.uiAutomation
    try {
      automation.adoptShellPermissionIdentity(REVOKE_WITHOUT_KILL, REVOKE_RUNTIME_PERMISSIONS)
      try {
        val type = Class.forName(PERMISSION_MANAGER)
        val manager = checkNotNull(context.getSystemService(type)) { "no $PERMISSION_MANAGER on this device" }
        type.getMethod(REVOKE_METHOD, String::class.java, Int::class.javaPrimitiveType)
          .invoke(manager, context.packageName, Process.myUid() / PER_USER_RANGE)
      } finally {
        automation.dropShellPermissionIdentity()
      }
      check(!allowed(context)) { "notifications are still allowed after $REVOKE_METHOD" }
    } catch (failure: ReflectiveOperationException) {
      takeBackFailure = failure
    } catch (failure: RuntimeException) {
      takeBackFailure = failure
    }
  }

  /** Fails, saying why, unless notifications are not allowed (and so the F-23 question can be asked). */
  fun assertNeverAllowed(context: Context) {
    check(!allowed(context)) {
      "notifications are allowed at the start of this test; PerTestIsolation could not take an earlier test's grant " +
        "back: ${takeBackFailure ?: "no failure was recorded"}"
    }
  }

  private const val PERMISSION_MANAGER = "android.permission.PermissionManager"
  private const val REVOKE_METHOD = "revokePostNotificationPermissionWithoutKillForTest"
  private const val REVOKE_WITHOUT_KILL = "android.permission.REVOKE_POST_NOTIFICATIONS_WITHOUT_KILL"
  private const val REVOKE_RUNTIME_PERMISSIONS = "android.permission.REVOKE_RUNTIME_PERMISSIONS"

  /** The uids of one Android user (the platform's `UserHandle.PER_USER_RANGE`): a uid's user is uid / this. */
  private const val PER_USER_RANGE = 100_000
}
