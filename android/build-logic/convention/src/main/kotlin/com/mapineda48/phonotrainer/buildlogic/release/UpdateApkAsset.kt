package com.mapineda48.phonotrainer.buildlogic.release

import org.gradle.api.DefaultTask
import org.gradle.api.file.DirectoryProperty
import org.gradle.api.file.RegularFileProperty
import org.gradle.api.tasks.InputFile
import org.gradle.api.tasks.OutputDirectory
import org.gradle.api.tasks.PathSensitive
import org.gradle.api.tasks.PathSensitivity
import org.gradle.api.tasks.TaskAction
import org.gradle.work.DisableCachingByDefault

/**
 * Puts version N+1 of the app into a black-box test APK (X-AC7): `-Pphonotrainer.updateApk=<path>` names an APK staged
 * by an earlier run (`:app:stageQaApk -Pphonotrainer.versionCode=<N+1>`), and this task copies it to
 * `assets/update/phonotrainer-update.apk` of the test APK, where `:qasmoke`'s `UpdateInPlaceTest` installs it over the
 * version N the managed device was given. Without the property the test APK carries nothing and the runner leaves the
 * test out (`notClass`, `phonotrainer.android.test`).
 */
@DisableCachingByDefault(because = "Copying one file is quicker than storing it in the cache")
abstract class UpdateApkAsset : DefaultTask() {
  @get:InputFile
  @get:PathSensitive(PathSensitivity.NONE)
  abstract val apk: RegularFileProperty

  @get:OutputDirectory
  abstract val outputDirectory: DirectoryProperty

  @TaskAction
  fun copy() {
    val directory = outputDirectory.get().asFile
    directory.deleteRecursively()
    apk.get().asFile.copyTo(directory.resolve("$ASSET_DIRECTORY/$ASSET_NAME"))
  }

  companion object {
    const val PROPERTY = "phonotrainer.updateApk"

    /** The asset's path inside the test APK (the test reads `update/phonotrainer-update.apk`). */
    const val ASSET_DIRECTORY = "update"
    const val ASSET_NAME = "phonotrainer-update.apk"

    /** The test that installs it; the runner leaves it out of a run whose test APK does not carry the asset. */
    const val TEST_CLASS = "com.mapineda48.phonotrainer.qasmoke.UpdateInPlaceTest"
  }
}
