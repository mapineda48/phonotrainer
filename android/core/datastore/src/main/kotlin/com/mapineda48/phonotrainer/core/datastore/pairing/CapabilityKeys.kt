package com.mapineda48.phonotrainer.core.datastore.pairing

import androidx.datastore.preferences.core.MutablePreferences
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.longPreferencesKey
import androidx.datastore.preferences.core.stringPreferencesKey
import com.mapineda48.phonotrainer.core.domain.model.remote.Capabilities

/** The computer's capabilities in the pairing file: those it last said; [KNOWN] marks that it said them once. */
private object CapabilityKeys {
  val KNOWN = booleanPreferencesKey("caps_known")
  val LINK_DOWNLOADS = booleanPreferencesKey("caps_link_downloads")
  val DOWNLOADER_VERSION = stringPreferencesKey("caps_downloader_version")
  val DIALOGUE_SEPARATION = booleanPreferencesKey("caps_dialogue_separation")
  val RENDITIONS = booleanPreferencesKey("caps_renditions")
  val PHONE_VIDEO = booleanPreferencesKey("caps_phone_video")
  val RESUMABLE_UPLOADS = booleanPreferencesKey("caps_resumable_uploads")
  val RECORD_COMPARE = booleanPreferencesKey("caps_record_compare")
  val MAX_UPLOAD_BYTES = longPreferencesKey("caps_max_upload_bytes")
  val MAX_CHUNK_BYTES = longPreferencesKey("caps_max_chunk_bytes")
  val MAX_LINK_DURATION_S = longPreferencesKey("caps_max_link_duration_s")
  val FREE_BYTES = longPreferencesKey("caps_free_bytes")
}

internal fun Preferences.readCapabilities(): Capabilities? {
  if (this[CapabilityKeys.KNOWN] != true) return null
  return Capabilities(
    linkDownloads = this[CapabilityKeys.LINK_DOWNLOADS] ?: false,
    downloaderVersion = this[CapabilityKeys.DOWNLOADER_VERSION],
    dialogueSeparation = this[CapabilityKeys.DIALOGUE_SEPARATION] ?: false,
    renditions = this[CapabilityKeys.RENDITIONS] ?: false,
    phoneVideo = this[CapabilityKeys.PHONE_VIDEO] ?: false,
    resumableUploads = this[CapabilityKeys.RESUMABLE_UPLOADS] ?: false,
    recordCompare = this[CapabilityKeys.RECORD_COMPARE] ?: false,
    maxUploadBytes = this[CapabilityKeys.MAX_UPLOAD_BYTES] ?: 0,
    maxChunkBytes = this[CapabilityKeys.MAX_CHUNK_BYTES] ?: 0,
    maxLinkDurationS = this[CapabilityKeys.MAX_LINK_DURATION_S] ?: 0,
    freeBytes = this[CapabilityKeys.FREE_BYTES] ?: 0,
  )
}

internal fun MutablePreferences.writeCapabilities(capabilities: Capabilities) {
  this[CapabilityKeys.KNOWN] = true
  this[CapabilityKeys.LINK_DOWNLOADS] = capabilities.linkDownloads
  capabilities.downloaderVersion?.let { this[CapabilityKeys.DOWNLOADER_VERSION] = it } ?: remove(CapabilityKeys.DOWNLOADER_VERSION)
  this[CapabilityKeys.DIALOGUE_SEPARATION] = capabilities.dialogueSeparation
  this[CapabilityKeys.RENDITIONS] = capabilities.renditions
  this[CapabilityKeys.PHONE_VIDEO] = capabilities.phoneVideo
  this[CapabilityKeys.RESUMABLE_UPLOADS] = capabilities.resumableUploads
  this[CapabilityKeys.RECORD_COMPARE] = capabilities.recordCompare
  this[CapabilityKeys.MAX_UPLOAD_BYTES] = capabilities.maxUploadBytes
  this[CapabilityKeys.MAX_CHUNK_BYTES] = capabilities.maxChunkBytes
  this[CapabilityKeys.MAX_LINK_DURATION_S] = capabilities.maxLinkDurationS
  this[CapabilityKeys.FREE_BYTES] = capabilities.freeBytes
}
