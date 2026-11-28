import androidx.baselineprofile.gradle.producer.BaselineProfileProducerExtension
import com.android.build.api.dsl.TestExtension
import com.android.build.api.variant.TestAndroidComponentsExtension
import com.mapineda48.phonotrainer.buildlogic.BaselineProfileBuildTypes
import com.mapineda48.phonotrainer.buildlogic.HostComputerSetup
import com.mapineda48.phonotrainer.buildlogic.Sdk
import com.mapineda48.phonotrainer.buildlogic.library
import com.mapineda48.phonotrainer.buildlogic.libs
import com.mapineda48.phonotrainer.buildlogic.useHostComputer
import org.gradle.api.Plugin
import org.gradle.api.Project
import org.gradle.kotlin.dsl.configure
import org.gradle.kotlin.dsl.dependencies

/**
 * `phonotrainer.android.baselineprofile` (architecture 21.6): `:baselineprofile`, the black box of
 * `phonotrainer.android.test` (applied here) that is also the producer of the `androidx.baselineprofile` plugin. The
 * plugin derives two build types from `qa`, in this module and in `:app` (where `phonotrainer.android.application`
 * applies the consumer side):
 * - `nonMinifiedQa`: `qa` without R8, profileable; `BaselineProfileGenerator` records the profile on it, with the
 *   classes' real names, which R8 then rewrites for the minified builds;
 * - `benchmarkQa`: `qa` as it ships (R8 and resource shrinking), profileable; the Macrobenchmark tests measure it.
 *
 * Only those two variants exist. Both run on the managed device (`pixel9Api36`), never on a connected phone, against
 * the host-side fake computer with NFR-02's twenty clips, which their device test task starts on this computer
 * (build-logic `HostComputer.kt`, as for `:qasmoke`): `./gradlew :app:generateBaselineProfile` writes
 * `app/src/main/generated/baselineProfiles/`, and `./gradlew :baselineprofile:allDevicesBenchmarkQaAndroidTest`
 * measures start-up, the feed and the lesson (`baselineprofile/README.md`).
 */
class AndroidBaselineProfileConventionPlugin : Plugin<Project> {
  override fun apply(target: Project) {
    with(target) {
      pluginManager.apply("phonotrainer.android.test")
      pluginManager.apply("androidx.baselineprofile")

      extensions.configure<BaselineProfileProducerExtension> {
        managedDevices += Sdk.MANAGED_DEVICE
        useConnectedDevices = false
        // The measurements of work-plan WP-19 are taken on the managed emulator (the phone is WP-25's).
        skipBenchmarksOnEmulator = false
      }
      extensions.configure<TestExtension> {
        // Macrobenchmark refuses an emulator unless told; the numbers it gives there say so in decisions.md.
        defaultConfig.testInstrumentationRunnerArguments["androidx.benchmark.suppressErrors"] = "EMULATOR"
        // The profile and the timings follow a learner's phone, which animates (the feed's snap, the lesson sheet's
        // slide): `am instrument` leaves the animation scales alone here, unlike in every other suite.
        testOptions.animationsDisabled = false
      }
      // Registered after phonotrainer.android.test's filter (which keeps `qa` only), so this one decides.
      extensions.configure<TestAndroidComponentsExtension> {
        beforeVariants { variant -> variant.enable = variant.buildType in BaselineProfileBuildTypes.FROM_QA }
        // Each variant runs its own package: the plugin's rule filter would skip the other one's tests by assumption,
        // which the managed device reports as failures.
        onVariants { variant ->
          BaselineProfileBuildTypes.testPackage(variant.buildType)?.let { suffix ->
            variant.instrumentationRunnerArguments.put("package", variant.namespace.map { "$it.$suffix" })
          }
        }
      }

      useHostComputer(HostComputerSetup.BASELINE_PROFILE)

      dependencies {
        "implementation"(libs.library("androidx-benchmark-macro-junit4"))
      }
    }
  }
}
