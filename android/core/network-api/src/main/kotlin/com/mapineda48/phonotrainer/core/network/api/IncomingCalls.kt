package com.mapineda48.phonotrainer.core.network.api

import com.mapineda48.phonotrainer.core.domain.model.ServerId
import kotlinx.coroutines.flow.Flow

/**
 * What a computer's probe is signed with (docs/phone-link.md 6.1): the discovery key of a pairing, or the probe key of
 * the code that is being used to pair, when there is no [computer] yet.
 */
class ProbeKey(val computer: ServerId?, val bytes: ByteArray)

/**
 * A computer that holds one of the keys has dialed. Its probe is only a filter: the session still has to recognize it.
 * The connection belongs to whoever receives the call, also after the listening ends: a call that is not wanted is
 * hung up on by closing its stream.
 */
class IncomingCall(val computer: ServerId?, val transport: LinkTransport)

/**
 * The phone's door (docs/phone-link.md 5.2, 6.1, 6.4). The computer never listens, so the phone does, and only while
 * somebody collects: it answers the probes signed with one of the keys, says nothing to the others, and accepts a
 * connection only from an address it has just answered. Several may collect at once, a pairing beside the computers
 * already paired: each gets the calls of its own keys, and a key that two of them have, only one.
 */
interface IncomingCalls {
  fun listen(keys: List<ProbeKey>): Flow<IncomingCall>
}
