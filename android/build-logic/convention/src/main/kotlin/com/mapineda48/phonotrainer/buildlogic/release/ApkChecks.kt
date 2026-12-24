package com.mapineda48.phonotrainer.buildlogic.release

import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.Locale
import java.util.zip.ZipFile

/**
 * What `verifyReleaseApk` checks on the release APK (work-plan WP-19; architecture 21.6), as plain functions so that
 * the tests need neither Gradle nor the SDK:
 * - NFR-03, install size at most 40 MB: the APK's file size and `apkanalyzer`'s estimate of its download size;
 * - 16 KB page sizes (spec NFR-01): `zipalign -c -P 16 -v 4` (every uncompressed native library starts on a 16 KB
 *   boundary of the file), and every loadable segment of every 64-bit native library aligned to 16 KB or more, the
 *   ELF half that zipalign does not see (only 64-bit devices have 16 KB pages, so 32-bit libraries are listed, not
 *   judged).
 */
object ApkChecks {
  /** NFR-03: "install size ≤ 40 MB", read as decimal megabytes, the stricter of the two readings. */
  const val MAX_INSTALL_BYTES: Long = 40L * 1000 * 1000

  /** A 16 KB page. */
  const val PAGE_16K: Long = 16L * 1024

  /** The ABIs whose devices may run 16 KB pages. */
  val ABIS_64_BIT: Set<String> = setOf("arm64-v8a", "x86_64")

  // -----------------------------------------------------------------------------------------------------------------
  // Size

  /** The byte count `apkanalyzer apk file-size` or `download-size` prints (without `-h`), or null. */
  fun parseBytes(output: String): Long? =
    output.lines().map(String::trim).lastOrNull { it.isNotEmpty() }
      ?.takeIf { line -> line.all(Char::isDigit) }?.toLong()

  fun sizeProblems(fileBytes: Long, downloadBytes: Long, limit: Long = MAX_INSTALL_BYTES): List<String> = buildList {
    val over = "over NFR-03's ${megabytes(limit)}"
    if (fileBytes > limit) add("The release APK is ${megabytes(fileBytes)} ($fileBytes bytes), $over")
    if (downloadBytes > limit) {
      add("The release APK's download size is ${megabytes(downloadBytes)} ($downloadBytes bytes), $over")
    }
  }

  fun megabytes(bytes: Long): String = String.format(Locale.ROOT, "%.2f MB", bytes / 1_000_000.0)

  // -----------------------------------------------------------------------------------------------------------------
  // zipalign

  /**
   * The verdict of `zipalign -c -P 16 -v 4`: null when it verified, otherwise the problem with the entries it marked
   * as misaligned.
   */
  fun zipalignProblem(exitCode: Int, output: String): String? {
    val verified = exitCode == 0 && output.lines().any { it.trim() == "Verification successful" }
    if (verified) return null
    val bad = output.lines().map(String::trim).filter { "(BAD" in it }
    return "zipalign -c -P 16 -v 4 refused the release APK (exit $exitCode)" +
      if (bad.isEmpty()) ":\n${output.trim()}" else ": ${bad.joinToString("; ")}"
  }

  /** The `lib/` entries zipalign listed, with its verdict for each (`lib/x86_64/libfoo.so (OK)`). */
  fun zipalignNativeLines(output: String): List<String> =
    output.lines().map(String::trim).filter { " lib/" in it }.map { it.substringAfter(' ').trim() }

  // -----------------------------------------------------------------------------------------------------------------
  // ELF

  /** One native library of the APK and the alignment of each of its loadable segments. */
  data class NativeLibrary(val path: String, val abi: String, val is64Bit: Boolean, val loadAlignments: List<Long>) {
    val aligned16k: Boolean
      get() = loadAlignments.isNotEmpty() && loadAlignments.all { it >= PAGE_16K && it % PAGE_16K == 0L }
  }

  /** Every `lib/<abi>/<name>.so` of [apk]; a file that is not a readable ELF has no alignments. */
  fun nativeLibraries(apk: File): List<NativeLibrary> = ZipFile(apk).use { zip ->
    zip.entries().asSequence()
      .filter { !it.isDirectory && it.name.startsWith("lib/") && it.name.endsWith(".so") }
      .map { entry ->
        val bytes = zip.getInputStream(entry).use { it.readBytes() }
        val abi = entry.name.removePrefix("lib/").substringBefore('/')
        val elf = loadAlignments(bytes)
        NativeLibrary(entry.name, abi, elf?.first ?: (abi in ABIS_64_BIT), elf?.second.orEmpty())
      }
      .sortedBy { it.path }
      .toList()
  }

  fun elfProblems(libraries: List<NativeLibrary>): List<String> = libraries.mapNotNull { library ->
    when {
      library.loadAlignments.isEmpty() -> "${library.path} is not a readable ELF file with loadable segments"
      library.is64Bit && !library.aligned16k ->
        "${library.path} has loadable segments aligned to ${library.loadAlignments.distinct().joinToString()} bytes; " +
          "16 KB page sizes need $PAGE_16K or a multiple (link with -Wl,-z,max-page-size=16384)"
      else -> null
    }
  }

  /**
   * Whether [elf] is 64-bit, and the `p_align` of each `PT_LOAD` program header; null when it is not an ELF file or
   * its headers are cut short.
   */
  fun loadAlignments(elf: ByteArray): Pair<Boolean, List<Long>>? {
    if (elf.size < 52 || elf[0] != 0x7f.toByte() || elf[1] != 'E'.code.toByte() || elf[2] != 'L'.code.toByte() ||
      elf[3] != 'F'.code.toByte()
    ) {
      return null
    }
    val is64 = when (elf[4].toInt()) {
      1 -> false
      2 -> true
      else -> return null
    }
    val order = when (elf[5].toInt()) {
      1 -> ByteOrder.LITTLE_ENDIAN
      2 -> ByteOrder.BIG_ENDIAN
      else -> return null
    }
    val buffer = ByteBuffer.wrap(elf).order(order)
    if (is64 && elf.size < 64) return null
    val phoff = if (is64) buffer.getLong(32) else buffer.getInt(28).toLong() and 0xffffffffL
    val phentsize = buffer.getShort(if (is64) 54 else 42).toInt() and 0xffff
    val phnum = buffer.getShort(if (is64) 56 else 44).toInt() and 0xffff
    val minimum = if (is64) 56 else 32
    if (phentsize < minimum || phoff < 0 || phoff + phnum.toLong() * phentsize > elf.size) return null
    val alignments = (0 until phnum).mapNotNull { index ->
      val header = (phoff + index.toLong() * phentsize).toInt()
      if (buffer.getInt(header) != PT_LOAD) return@mapNotNull null
      if (is64) buffer.getLong(header + 48) else buffer.getInt(header + 28).toLong() and 0xffffffffL
    }
    return is64 to alignments
  }

  private const val PT_LOAD = 1

  // -----------------------------------------------------------------------------------------------------------------
  // SDK tools

  /** zipalign's `-P` (16 KB page alignment) came with build tools 35.0.0; an older zipalign prints its usage. */
  const val MIN_ZIPALIGN_BUILD_TOOLS = "35.0.0"

  /**
   * `zipalign` of the build tools [preferred] (the version the Android plugin builds with) when that is installed,
   * otherwise of the newest installed build tools, never older than [MIN_ZIPALIGN_BUILD_TOOLS]; null when there is
   * none, so that the task says to install them.
   */
  fun zipalign(sdk: File, preferred: String?, windows: Boolean): File? {
    val name = if (windows) "zipalign.exe" else "zipalign"
    val buildTools = File(sdk, "build-tools")
    val usable = { version: String -> compareVersions(version, MIN_ZIPALIGN_BUILD_TOOLS) >= 0 }
    preferred?.takeIf(usable)?.let { File(buildTools, "$it/$name") }?.takeIf { it.isFile }?.let { return it }
    val installed = buildTools.listFiles().orEmpty().filter { usable(it.name) && File(it, name).isFile }
    return newest(installed)?.let { File(it, name) }
  }

  /** What `verifyReleaseApk` says when [zipalign] found none: build tools older than 35.0.0 do not count. */
  fun missingZipalign(sdk: File, preferred: String?): String {
    val install = preferred?.takeIf { compareVersions(it, MIN_ZIPALIGN_BUILD_TOOLS) >= 0 } ?: "36.0.0"
    return "No zipalign of build tools $MIN_ZIPALIGN_BUILD_TOOLS or newer under $sdk/build-tools (an older zipalign " +
      "has no -P option): install build tools $MIN_ZIPALIGN_BUILD_TOOLS or newer " +
      "(sdkmanager \"build-tools;$install\") to check 16 KB alignment"
  }

  /** `apkanalyzer` of the SDK Command-line Tools: `cmdline-tools/latest`, otherwise the newest installed version. */
  fun apkanalyzer(sdk: File, windows: Boolean): File? {
    val name = if (windows) "apkanalyzer.bat" else "apkanalyzer"
    val tools = File(sdk, "cmdline-tools")
    File(tools, "latest/bin/$name").takeIf { it.isFile }?.let { return it }
    return newest(tools.listFiles().orEmpty().filter { File(it, "bin/$name").isFile })?.let { File(it, "bin/$name") }
  }

  /** The directory with the highest dotted version name (`36.0.0` over `35.0.1`; a non-numeric part counts as 0). */
  private fun newest(directories: List<File>): File? =
    directories.maxWithOrNull { a, b -> compareVersions(a.name, b.name) }

  /** Dotted version names compared part by part (`36.0.0` over `35.0.1`; a non-numeric part counts as 0). */
  fun compareVersions(a: String, b: String): Int {
    val x = a.split('.', '-').map { it.toIntOrNull() ?: 0 }
    val y = b.split('.', '-').map { it.toIntOrNull() ?: 0 }
    return (0 until maxOf(x.size, y.size)).map { x.getOrElse(it) { 0 }.compareTo(y.getOrElse(it) { 0 }) }
      .firstOrNull { it != 0 } ?: 0
  }
}
