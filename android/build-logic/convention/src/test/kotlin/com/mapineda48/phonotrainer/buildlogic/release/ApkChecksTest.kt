package com.mapineda48.phonotrainer.buildlogic.release

import com.google.common.truth.Truth.assertThat
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** The verdicts of `verifyReleaseApk`: NFR-03's size, zipalign's 16 KB check and the native libraries' ELF segments. */
class ApkChecksTest {
  @get:Rule
  val temporary = TemporaryFolder()

  // -----------------------------------------------------------------------------------------------------------------
  // Size

  @Test
  fun anApkUpToFortyMegabytesPassesAndOneByteMoreFails() {
    assertThat(ApkChecks.sizeProblems(9_249_240, 5_236_164)).isEmpty()
    assertThat(ApkChecks.sizeProblems(40_000_000, 40_000_000)).isEmpty()

    assertThat(ApkChecks.sizeProblems(40_000_001, 21_000_000)).containsExactly(
      "The release APK is 40.00 MB (40000001 bytes), over NFR-03's 40.00 MB",
    )
    assertThat(ApkChecks.sizeProblems(52_000_000, 41_500_000)).hasSize(2)
  }

  @Test
  fun apkanalyzerPrintsTheByteCountOnItsLastLine() {
    assertThat(ApkChecks.parseBytes("9249240\n")).isEqualTo(9_249_240L)
    assertThat(ApkChecks.parseBytes("Warning: an SDK component is out of date\r\n5236164\r\n")).isEqualTo(5_236_164L)
    assertThat(ApkChecks.parseBytes("8.8MB\n")).isNull()
    assertThat(ApkChecks.parseBytes("")).isNull()
  }

  // -----------------------------------------------------------------------------------------------------------------
  // zipalign

  @Test
  fun zipalignsVerificationPassesAndAMisalignedLibraryFails() {
    val verified = """
      Verifying alignment of app-release.apk (4)...
            49 AndroidManifest.xml (OK - compressed)
       6389760 lib/arm64-v8a/libandroidx.graphics.path.so (OK)
      Verification successful
    """.trimIndent()
    val refused = """
      Verifying alignment of app-release.apk (4)...
       6389764 lib/arm64-v8a/libandroidx.graphics.path.so (BAD - 4100)
      Verification FAILED
    """.trimIndent()

    assertThat(ApkChecks.zipalignProblem(0, verified)).isNull()
    assertThat(ApkChecks.zipalignNativeLines(verified)).containsExactly("lib/arm64-v8a/libandroidx.graphics.path.so (OK)")
    assertThat(ApkChecks.zipalignProblem(1, refused)).isEqualTo(
      "zipalign -c -P 16 -v 4 refused the release APK (exit 1): 6389764 lib/arm64-v8a/libandroidx.graphics.path.so (BAD - 4100)",
    )
    // An exit code of 0 without the verdict is not a pass.
    assertThat(ApkChecks.zipalignProblem(0, "Unable to open 'app-release.apk' as zip archive")).isNotNull()
  }

  // -----------------------------------------------------------------------------------------------------------------
  // ELF

  @Test
  fun theLoadSegmentsOfASixtyFourBitLibraryAreRead() {
    val elf = elf(is64 = true, PT_LOAD to 16_384L, PT_DYNAMIC to 8L, PT_LOAD to 65_536L)

    assertThat(ApkChecks.loadAlignments(elf)).isEqualTo(true to listOf(16_384L, 65_536L))
  }

  @Test
  fun theLoadSegmentsOfThirtyTwoBitAndBigEndianLibrariesAreRead() {
    assertThat(ApkChecks.loadAlignments(elf(is64 = false, PT_LOAD to 4_096L))).isEqualTo(false to listOf(4_096L))
    assertThat(ApkChecks.loadAlignments(elf(is64 = true, PT_LOAD to 16_384L, order = ByteOrder.BIG_ENDIAN)))
      .isEqualTo(true to listOf(16_384L))
  }

  @Test
  fun aFileThatIsNotElfOrIsCutShortIsNotRead() {
    assertThat(ApkChecks.loadAlignments("not an ELF file at all, only text".repeat(4).toByteArray())).isNull()
    assertThat(ApkChecks.loadAlignments(elf(is64 = true, PT_LOAD to 16_384L).copyOf(70))).isNull()
  }

  @Test
  fun sixtyFourBitLibrariesNeedSixteenKbSegmentsAndOthersAreListed() {
    val apk = apk(
      "lib/arm64-v8a/libgood.so" to elf(is64 = true, PT_LOAD to 16_384L, PT_LOAD to 16_384L),
      "lib/x86_64/libbad.so" to elf(is64 = true, PT_LOAD to 4_096L, PT_LOAD to 16_384L),
      "lib/armeabi-v7a/libold.so" to elf(is64 = false, PT_LOAD to 4_096L),
      "lib/x86/libtext.so" to "not an ELF file at all, only text".repeat(4).toByteArray(),
      "assets/notes.so.txt" to byteArrayOf(1),
    )

    val libraries = ApkChecks.nativeLibraries(apk)

    assertThat(libraries.map { it.path }).containsExactly(
      "lib/arm64-v8a/libgood.so", "lib/armeabi-v7a/libold.so", "lib/x86/libtext.so", "lib/x86_64/libbad.so",
    ).inOrder()
    assertThat(ApkChecks.elfProblems(libraries)).containsExactly(
      "lib/x86/libtext.so is not a readable ELF file with loadable segments",
      "lib/x86_64/libbad.so has loadable segments aligned to 4096, 16384 bytes; 16 KB page sizes need 16384 or a " +
        "multiple (link with -Wl,-z,max-page-size=16384)",
    ).inOrder()
  }

  // -----------------------------------------------------------------------------------------------------------------
  // SDK tools

  @Test
  fun zipalignComesFromThePluginsBuildToolsOrElseTheNewestInstalled() {
    val sdk = temporary.newFolder("sdk")
    listOf("35.0.1", "36.0.0", "9.0.0").forEach { tool(sdk, "build-tools/$it/zipalign") }
    tool(sdk, "build-tools/37.0.0-rc1/other")

    assertThat(ApkChecks.zipalign(sdk, "35.0.1", windows = false)).isEqualTo(File(sdk, "build-tools/35.0.1/zipalign"))
    assertThat(ApkChecks.zipalign(sdk, "35.0.0", windows = false)).isEqualTo(File(sdk, "build-tools/36.0.0/zipalign"))
    assertThat(ApkChecks.zipalign(sdk, null, windows = true)).isNull()
  }

  @Test
  fun olderBuildToolsThanTheFirstWithPageAlignmentAreNeverUsedAndTheTaskSaysWhatToInstall() {
    val sdk = temporary.newFolder("sdk")
    listOf("34.0.0", "30.0.3").forEach { tool(sdk, "build-tools/$it/zipalign") }

    // An older zipalign has no -P: its usage text would read as an alignment failure.
    assertThat(ApkChecks.zipalign(sdk, "34.0.0", windows = false)).isNull()
    assertThat(ApkChecks.zipalign(sdk, null, windows = false)).isNull()
    assertThat(ApkChecks.missingZipalign(sdk, "34.0.0")).contains(
      "install build tools 35.0.0 or newer (sdkmanager \"build-tools;36.0.0\")",
    )
    assertThat(ApkChecks.missingZipalign(sdk, "36.1.0")).contains("(sdkmanager \"build-tools;36.1.0\")")

    tool(sdk, "build-tools/35.0.0/zipalign")
    assertThat(ApkChecks.zipalign(sdk, "34.0.0", windows = false)).isEqualTo(File(sdk, "build-tools/35.0.0/zipalign"))
  }

  @Test
  fun apkanalyzerComesFromTheLatestCommandLineToolsOrElseTheNewestInstalled() {
    val sdk = temporary.newFolder("sdk")
    tool(sdk, "cmdline-tools/9.0/bin/apkanalyzer.bat")
    tool(sdk, "cmdline-tools/12.0/bin/apkanalyzer.bat")

    assertThat(ApkChecks.apkanalyzer(sdk, windows = true)).isEqualTo(File(sdk, "cmdline-tools/12.0/bin/apkanalyzer.bat"))
    tool(sdk, "cmdline-tools/latest/bin/apkanalyzer.bat")
    assertThat(ApkChecks.apkanalyzer(sdk, windows = true)).isEqualTo(File(sdk, "cmdline-tools/latest/bin/apkanalyzer.bat"))
    assertThat(ApkChecks.apkanalyzer(sdk, windows = false)).isNull()
  }

  // -----------------------------------------------------------------------------------------------------------------

  private fun tool(sdk: File, path: String) {
    File(sdk, path).apply { parentFile.mkdirs() }.writeText("")
  }

  private fun apk(vararg entries: Pair<String, ByteArray>): File {
    val file = temporary.newFile("app-release.apk")
    ZipOutputStream(file.outputStream()).use { zip ->
      entries.forEach { (name, bytes) ->
        zip.putNextEntry(ZipEntry(name))
        zip.write(bytes)
        zip.closeEntry()
      }
    }
    return file
  }

  /** A minimal ELF file: the header, then one program header per segment (type and alignment), nothing else. */
  private fun elf(is64: Boolean, vararg segments: Pair<Int, Long>, order: ByteOrder = ByteOrder.LITTLE_ENDIAN): ByteArray {
    val headerSize = if (is64) 64 else 52
    val entrySize = if (is64) 56 else 32
    val buffer = ByteBuffer.allocate(headerSize + entrySize * segments.size).order(order)
    buffer.put(byteArrayOf(0x7f, 'E'.code.toByte(), 'L'.code.toByte(), 'F'.code.toByte()))
    buffer.put(if (is64) 2 else 1)
    buffer.put(if (order == ByteOrder.LITTLE_ENDIAN) 1 else 2)
    if (is64) {
      buffer.putLong(32, headerSize.toLong())
      buffer.putShort(54, entrySize.toShort())
      buffer.putShort(56, segments.size.toShort())
    } else {
      buffer.putInt(28, headerSize)
      buffer.putShort(42, entrySize.toShort())
      buffer.putShort(44, segments.size.toShort())
    }
    segments.forEachIndexed { index, (type, align) ->
      val at = headerSize + index * entrySize
      buffer.putInt(at, type)
      if (is64) buffer.putLong(at + 48, align) else buffer.putInt(at + 28, align.toInt())
    }
    return buffer.array()
  }

  private companion object {
    const val PT_LOAD = 1
    const val PT_DYNAMIC = 2
  }
}
