package com.mapineda48.phonotrainer.core.network.guard

import app.cash.turbine.test
import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.domain.model.AppError
import com.mapineda48.phonotrainer.core.domain.model.HostPort
import com.mapineda48.phonotrainer.core.domain.model.remote.ChannelEvent
import com.mapineda48.phonotrainer.core.network.api.ApiResult
import com.mapineda48.phonotrainer.core.network.support.TestStack
import com.mapineda48.phonotrainer.core.testing.computer.FakeComputer
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.Proxy
import java.net.ServerSocket
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.runBlocking
import okhttp3.Call
import okhttp3.EventListener
import okhttp3.Request
import org.junit.After
import org.junit.Test

/**
 * The end-to-end test set's listener of every call (architecture 21.5, spec X-AC1): `ComputerHttp` gives it each call
 * of every client after the cleartext guard's listener, so it hears every connection the guard allowed and every
 * request sent on one, signed or not, and nothing the guard refused; the job channel's upgrade, which OkHttp runs with
 * no listener, reaches it too.
 */
class CallObserverTest {
  private val computer = FakeComputer().start()
  private val observer = Observer()
  private val stack = TestStack(computer, observer = observer)

  /** A listener on another loopback port, which the guard never lets the phone reach. */
  private val elsewhere = ServerSocket(0, 1, InetAddress.getByName(FakeComputer.HOST))
  private val elsewhereAddress = HostPort(FakeComputer.HOST, elsewhere.localPort)

  @After
  fun close() {
    elsewhere.close()
    stack.close()
    computer.close()
  }

  @Test
  fun itHearsEveryConnectionAndRequestTheComputerReceivedAndNothingTheGuardRefused() = runBlocking<Unit> {
    stack.pair()
    assertThat(stack.client.library()).isInstanceOf(ApiResult.Ok::class.java)
    val refused = stack.peers.withCandidate(computer.address) { stack.client.hello(elsewhereAddress) }

    assertThat(refused).isEqualTo(ApiResult.Failed(AppError.Computer.Guarded))
    assertThat(observer.connections.distinct()).containsExactly(computer.address)
    assertThat(observer.requests.map { it.address }.distinct()).containsExactly(computer.address)
    assertThat(observer.requests.map { "${it.method} ${it.target}" })
      .containsAtLeastElementsIn(computer.requests.map { "${it.method} ${it.target}" })
    // The PT1 signature is added per attempt by a network interceptor, before the headers go out.
    assertThat(observer.requests.single { it.target == "/api/phone/library" }.signed).isTrue()
    assertThat(observer.requests.first { it.target.startsWith("/api/phone/hello") }.signed).isFalse()
  }

  @Test
  fun itHearsTheJobChannelsUpgradeWhichOkHttpRunsWithNoListener() = runBlocking<Unit> {
    stack.pair()
    val before = observer.requests.size

    stack.channel.open().test(timeout = 5.seconds) {
      assertThat(awaitItem()).isInstanceOf(ChannelEvent.Hello::class.java)
      cancelAndIgnoreRemainingEvents()
    }

    val upgrade = observer.requests.drop(before).single { it.target == "/api/phone/events" }
    assertThat(upgrade.address).isEqualTo(computer.address)
    assertThat(upgrade.signed).isTrue()
    assertThat(observer.connections.distinct()).containsExactly(computer.address)
    assertThat(observer.requests.map { "${it.method} ${it.target}" })
      .containsAtLeastElementsIn(computer.requests.map { "${it.method} ${it.target}" })
  }

  private data class Heard(val address: HostPort, val method: String, val target: String, val signed: Boolean)

  private class Observer : EventListener(), EventListener.Factory {
    val connections = CopyOnWriteArrayList<HostPort>()
    val requests = CopyOnWriteArrayList<Heard>()

    override fun create(call: Call): EventListener = this

    override fun connectStart(call: Call, inetSocketAddress: InetSocketAddress, proxy: Proxy) {
      connections += HostPort(inetSocketAddress.address.hostAddress.orEmpty(), inetSocketAddress.port)
    }

    override fun requestHeadersEnd(call: Call, request: Request) {
      val url = request.url
      val target = url.encodedPath + (url.encodedQuery?.let { "?$it" } ?: "")
      requests += Heard(HostPort(url.host, url.port), request.method, target, request.header("Authorization") != null)
    }
  }
}
