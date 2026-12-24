package com.mapineda48.phonotrainer.qasmoke

import android.content.ContentProvider
import android.content.ContentValues
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import java.io.File
import java.io.FileNotFoundException
import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * The "other app" of the share test: it serves one synthetic two-second silent WAV (server-contract 12's upload), made
 * in this test APK's cache on first use, to whoever holds a read grant for [URI]. Not exported; the share intent
 * grants the app under test read access, as a real sharing app's would.
 */
class SyntheticAudioProvider : ContentProvider() {
  override fun onCreate(): Boolean = true

  override fun getType(uri: Uri): String? = if (uri == URI) TYPE else null

  override fun query(
    uri: Uri,
    projection: Array<out String>?,
    selection: String?,
    selectionArgs: Array<out String>?,
    sortOrder: String?,
  ): Cursor? {
    if (uri != URI) return null
    val columns = projection ?: arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
    return MatrixCursor(columns, 1).apply {
      addRow(columns.map { column ->
        when (column) {
          OpenableColumns.DISPLAY_NAME -> NAME
          OpenableColumns.SIZE -> file().length()
          else -> null
        }
      })
    }
  }

  override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
    if (uri != URI || mode != "r") throw FileNotFoundException("$uri ($mode)")
    return ParcelFileDescriptor.open(file(), ParcelFileDescriptor.MODE_READ_ONLY)
  }

  override fun insert(uri: Uri, values: ContentValues?): Uri? = null

  override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?): Int = 0

  override fun update(uri: Uri, values: ContentValues?, selection: String?, selectionArgs: Array<out String>?): Int = 0

  @Synchronized
  private fun file(): File {
    val file = File(checkNotNull(context).cacheDir, NAME)
    if (!file.isFile) file.writeBytes(silentWav())
    return file
  }

  companion object {
    /** Not under the app's package name: the app refuses those authorities as its own (security review M-4). */
    const val AUTHORITY = "phonotrainer.qasmoke.sharedaudio"
    const val NAME = "qasmoke-silence.wav"
    const val TYPE = "audio/wav"
    val URI: Uri = Uri.parse("content://$AUTHORITY/$NAME")

    private const val SECONDS = 2
    private const val RATE = 16_000
    private const val BYTES_PER_SAMPLE = 2
    private const val HEADER = 44

    /** A mono 16-bit PCM WAV of [SECONDS] of silence. */
    fun silentWav(): ByteArray {
      val data = SECONDS * RATE * BYTES_PER_SAMPLE
      return ByteBuffer.allocate(HEADER + data).order(ByteOrder.LITTLE_ENDIAN).apply {
        put("RIFF".toByteArray(Charsets.US_ASCII))
        putInt(HEADER - 8 + data)
        put("WAVEfmt ".toByteArray(Charsets.US_ASCII))
        putInt(16) // the fmt chunk's size
        putShort(1) // PCM
        putShort(1) // mono
        putInt(RATE)
        putInt(RATE * BYTES_PER_SAMPLE)
        putShort(BYTES_PER_SAMPLE.toShort())
        putShort((BYTES_PER_SAMPLE * 8).toShort())
        put("data".toByteArray(Charsets.US_ASCII))
        putInt(data)
      }.array()
    }
  }
}
