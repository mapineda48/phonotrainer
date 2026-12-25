package com.mapineda48.phonotrainer.feature.connect

import androidx.annotation.StringRes

/**
 * The class of an address, never the address (architecture 20.3, security review L-7): what "Copy diagnostics" says
 * instead of the computer's address ("private 192.168/16", "link-local").
 */
internal enum class AddressClass(@StringRes val words: Int) {
  PRIVATE_10(R.string.address_class_private_10),
  PRIVATE_172(R.string.address_class_private_172),
  PRIVATE_192(R.string.address_class_private_192),
  LINK_LOCAL(R.string.address_class_link_local),
  LOOPBACK(R.string.address_class_loopback),
  OTHER(R.string.address_class_other),
  ;

  companion object {
    fun of(host: String): AddressClass {
      val o = octets(host) ?: return OTHER
      return when {
        o[0] == 10 -> PRIVATE_10
        o[0] == 172 && o[1] in 16..31 -> PRIVATE_172
        o[0] == 192 && o[1] == 168 -> PRIVATE_192
        o[0] == 169 && o[1] == 254 -> LINK_LOCAL
        o[0] == 127 -> LOOPBACK
        else -> OTHER
      }
    }

    /** The octets of an IPv4 literal, or null. */
    private fun octets(host: String): List<Int>? =
      host.split('.').map { it.toIntOrNull() ?: return null }.takeIf { all -> all.size == 4 && all.all { it in 0..255 } }
  }
}
