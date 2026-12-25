package com.mapineda48.phonotrainer.core.connectivity.support

import java.io.File
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long

/**
 * `crates/link/tests/vectors.json`, computed from docs/phone-link.md by `tools/link/vectors.py`. The computer is tested
 * against the same file, which is read where it is so that no copy of it can fall behind.
 */
internal class LinkVector(private val fields: JsonObject) {
  fun text(name: String): String = fields.getValue(name).jsonPrimitive.content

  fun number(name: String): Long = fields.getValue(name).jsonPrimitive.long

  fun bytes(name: String): ByteArray = text(name).chunked(2) { it.toString().toInt(16).toByte() }.toByteArray()

  override fun toString(): String = text("name")

  companion object {
    /** Relative to this module's directory, the test working directory. */
    private val FILE = File("../../../crates/link/tests/vectors.json")
    private val all: JsonObject by lazy { Json.parseToJsonElement(FILE.readText()).jsonObject }

    fun pairings(): List<LinkVector> = list("pairings")

    fun datagrams(): List<LinkVector> = list("datagrams")

    private fun list(name: String): List<LinkVector> =
      all.getValue(name).jsonArray.map { LinkVector(it.jsonObject) }.also { check(it.isNotEmpty()) }
  }
}
