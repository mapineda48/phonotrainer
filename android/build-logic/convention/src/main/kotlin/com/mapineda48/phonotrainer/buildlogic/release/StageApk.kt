package com.mapineda48.phonotrainer.buildlogic.release

import com.android.build.api.variant.BuiltArtifactsLoader
import java.io.File
import org.gradle.api.DefaultTask
import org.gradle.api.GradleException
import org.gradle.api.file.DirectoryProperty
import org.gradle.api.provider.Property
import org.gradle.api.tasks.Input
import org.gradle.api.tasks.InputFiles
import org.gradle.api.tasks.Internal
import org.gradle.api.tasks.PathSensitive
import org.gradle.api.tasks.PathSensitivity
import org.gradle.api.tasks.TaskAction
import org.gradle.api.tasks.UntrackedTask

/**
 * `stage<Variant>Apk` (X-AC7): copies the variant's APK to `build/outputs/apk-versions/` under a name that carries
 * its build type, `versionCode` and `versionName` ([AppVersion.stagedName]), so that the builds of version N and N+1
 * (two Gradle runs, the second with `-Pphonotrainer.versionCode`) sit side by side for the update test.
 */
@UntrackedTask(because = "It keeps the APK of every version staged before; Gradle would delete them as stale outputs")
abstract class StageApk : DefaultTask() {
  @get:InputFiles
  @get:PathSensitive(PathSensitivity.NAME_ONLY)
  abstract val apkDirectory: DirectoryProperty

  @get:Internal
  abstract val builtArtifactsLoader: Property<BuiltArtifactsLoader>

  @get:Input
  abstract val buildType: Property<String>

  @get:Internal
  abstract val destination: DirectoryProperty

  @TaskAction
  fun stage() {
    val artifacts = builtArtifactsLoader.get().load(apkDirectory.get())
      ?: throw GradleException("No APK in ${apkDirectory.get().asFile}")
    val output = artifacts.elements.singleOrNull()
      ?: throw GradleException("Expected one APK, found ${artifacts.elements.size}")
    val apk = File(output.outputFile)
    // The Android plugin names an APK without a signing configuration `<module>-<build type>-unsigned.apk`.
    val unsigned = apk.name.endsWith("-unsigned.apk")
    val name = AppVersion.stagedName(buildType.get(), output.versionCode, output.versionName, unsigned)
    val target = destination.get().asFile.resolve(name)
    apk.copyTo(target, overwrite = true)
    logger.lifecycle(
      "Staged ${apk.name} (versionCode ${output.versionCode}, versionName ${output.versionName}) as $target",
    )
  }
}
