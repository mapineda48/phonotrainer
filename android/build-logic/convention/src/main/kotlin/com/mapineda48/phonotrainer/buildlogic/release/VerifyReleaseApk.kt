package com.mapineda48.phonotrainer.buildlogic.release

import com.android.build.api.variant.BuiltArtifactsLoader
import java.io.ByteArrayOutputStream
import java.io.File
import javax.inject.Inject
import org.gradle.api.DefaultTask
import org.gradle.api.GradleException
import org.gradle.api.file.DirectoryProperty
import org.gradle.api.file.RegularFileProperty
import org.gradle.api.provider.Property
import org.gradle.api.tasks.Input
import org.gradle.api.tasks.InputFiles
import org.gradle.api.tasks.Internal
import org.gradle.api.tasks.Optional
import org.gradle.api.tasks.OutputFile
import org.gradle.api.tasks.PathSensitive
import org.gradle.api.tasks.PathSensitivity
import org.gradle.api.tasks.TaskAction
import org.gradle.process.ExecOperations
import org.gradle.work.DisableCachingByDefault

/**
 * `verifyReleaseApk` (work-plan WP-19; architecture 21.6): measures the release APK with the SDK's `apkanalyzer`
 * (file size and download size) against NFR-03's 40 MB, checks its 16 KB alignment with `zipalign -c -P 16 -v 4`, and
 * reads every 64-bit native library's loadable segments ([ApkChecks]). It finalizes `assembleRelease`, so every
 * release build is checked; the report goes to `build/reports/release/verifyReleaseApk.txt` and its numbers to the
 * console.
 */
@DisableCachingByDefault(because = "It runs the SDK's tools on a local APK, which takes seconds")
abstract class VerifyReleaseApk : DefaultTask() {
  /** The variant's APK directory (`SingleArtifact.APK`): the APK and its `output-metadata.json`. */
  @get:InputFiles
  @get:PathSensitive(PathSensitivity.NAME_ONLY)
  abstract val apkDirectory: DirectoryProperty

  @get:Internal
  abstract val builtArtifactsLoader: Property<BuiltArtifactsLoader>

  /** The Android SDK; its tools are found when the task runs, so a missing tool fails with how to install it. */
  @get:Internal
  abstract val sdkDirectory: DirectoryProperty

  /** The build tools the Android plugin builds with; zipalign falls back to the newest installed ones. */
  @get:Input
  @get:Optional
  abstract val buildToolsVersion: Property<String>

  @get:Input
  abstract val maxBytes: Property<Long>

  @get:OutputFile
  abstract val report: RegularFileProperty

  @get:Inject
  abstract val execOperations: ExecOperations

  @TaskAction
  fun verify() {
    val artifacts = builtArtifactsLoader.get().load(apkDirectory.get())
      ?: throw GradleException("No APK in ${apkDirectory.get().asFile}")
    val output = artifacts.elements.singleOrNull()
      ?: throw GradleException("Expected one release APK, found ${artifacts.elements.size}")
    val apk = File(output.outputFile)

    val sdk = sdkDirectory.get().asFile
    val windows = System.getProperty("os.name").orEmpty().startsWith("Windows")
    val apkanalyzer = ApkChecks.apkanalyzer(sdk, windows) ?: throw GradleException(
      "apkanalyzer is not installed under $sdk/cmdline-tools: install the Android SDK Command-line Tools " +
        "(sdkmanager \"cmdline-tools;latest\") to measure the release APK (NFR-03)",
    )
    val zipalign = ApkChecks.zipalign(sdk, buildToolsVersion.orNull, windows) ?: throw GradleException(
      "zipalign is not installed under $sdk/build-tools: install build tools 35.0.0 or newer " +
        "(sdkmanager \"build-tools;${buildToolsVersion.orNull ?: "36.0.0"}\") to check 16 KB alignment",
    )

    val fileBytes = bytes(apkanalyzer, "file-size", apk)
    val downloadBytes = bytes(apkanalyzer, "download-size", apk)
    val (zipalignExit, zipalignOutput) = run(zipalign.path, "-c", "-P", "16", "-v", "4", apk.path)
      .let { (exit, output, errors) -> exit to output + errors }
    val libraries = ApkChecks.nativeLibraries(apk)

    val problems = ApkChecks.sizeProblems(fileBytes, downloadBytes, maxBytes.get()) +
      listOfNotNull(ApkChecks.zipalignProblem(zipalignExit, zipalignOutput)) +
      ApkChecks.elfProblems(libraries)

    val text = buildString {
      appendLine("Release APK ${apk.name}: versionCode ${output.versionCode}, versionName ${output.versionName}")
      appendLine(
        "Size (apkanalyzer): file ${ApkChecks.megabytes(fileBytes)} ($fileBytes bytes), download " +
          "${ApkChecks.megabytes(downloadBytes)} ($downloadBytes bytes); " +
          "NFR-03 limit ${ApkChecks.megabytes(maxBytes.get())}",
      )
      appendLine(
        "zipalign -c -P 16 -v 4 (${zipalign.parentFile.name}): " +
          if (ApkChecks.zipalignProblem(zipalignExit, zipalignOutput) == null) "verification successful" else "FAILED",
      )
      ApkChecks.zipalignNativeLines(zipalignOutput).forEach { appendLine("  $it") }
      val required = ApkChecks.ABIS_64_BIT.joinToString()
      appendLine("Native libraries (loadable segment alignment; 16 KB required for $required):")
      libraries.forEach { library ->
        val aligned = if (library.aligned16k) "16 KB aligned" else "not 16 KB aligned"
        val verdict = if (library.is64Bit) aligned.replaceFirst("not", "NOT") else "$aligned; 32-bit, not required"
        appendLine("  ${library.path}: ${library.loadAlignments.joinToString()} ($verdict)")
      }
      if (libraries.isEmpty()) appendLine("  none")
      appendLine(if (problems.isEmpty()) "Result: passed" else "Result: ${problems.size} problem(s)")
      problems.forEach { appendLine("  - $it") }
    }
    report.get().asFile.writeText(text)

    if (problems.isNotEmpty()) {
      throw GradleException(
        "The release APK fails ${problems.size} check(s) (NFR-03, 16 KB alignment); report: ${report.get().asFile}\n" +
          problems.joinToString("\n") { "  - $it" },
      )
    }
    logger.lifecycle(
      "Release APK: ${ApkChecks.megabytes(fileBytes)} file, ${ApkChecks.megabytes(downloadBytes)} download " +
        "(NFR-03 limit ${ApkChecks.megabytes(maxBytes.get())}); 16 KB aligned (zipalign -P 16, " +
        "${libraries.count { it.is64Bit }} 64-bit native libraries); report: ${report.get().asFile}",
    )
  }

  private fun bytes(apkanalyzer: File, command: String, apk: File): Long {
    val (exit, output, errors) = run(apkanalyzer.path, "apk", command, apk.path)
    return ApkChecks.parseBytes(output).takeIf { exit == 0 }
      ?: throw GradleException("apkanalyzer apk $command failed (exit $exit):\n${(output + errors).trim()}")
  }

  /** Runs [command]; its exit code, standard output and standard error. */
  private fun run(vararg command: String): Triple<Int, String, String> {
    val out = ByteArrayOutputStream()
    val err = ByteArrayOutputStream()
    val result = execOperations.exec {
      commandLine(*command)
      standardOutput = out
      errorOutput = err
      isIgnoreExitValue = true
    }
    return Triple(result.exitValue, out.toString(Charsets.UTF_8), err.toString(Charsets.UTF_8))
  }
}
