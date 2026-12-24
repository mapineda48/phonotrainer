import com.mapineda48.phonotrainer.buildlogic.HostComputerSetup
import com.mapineda48.phonotrainer.buildlogic.useHostComputer
import org.gradle.api.Plugin
import org.gradle.api.Project

/**
 * `phonotrainer.android.test.hostcomputer` (architecture 2.3, 21.6; server-contract 12): `phonotrainer.android.test`
 * plus the host-side fake computer its tests run against. The module's device test task starts
 * `scripts/device-qa/host_computer.py` on this computer through a harness that the emulator reaches at `10.0.2.2`, and
 * stops it when the build ends (build-logic `HostComputer.kt`). Applied only by `:qasmoke`:
 * `./gradlew :qasmoke:pixel9Api36QaAndroidTest`, under the GMD lock. (`phonotrainer.android.baselineprofile` gives
 * `:baselineprofile` the same fake computer with twenty clips.)
 */
class AndroidTestHostComputerConventionPlugin : Plugin<Project> {
  override fun apply(target: Project) {
    with(target) {
      pluginManager.apply("phonotrainer.android.test")
      useHostComputer(HostComputerSetup.QASMOKE)
    }
  }
}
