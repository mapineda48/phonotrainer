package com.mapineda48.phonotrainer.core.network.http

import com.mapineda48.phonotrainer.core.network.api.ApiResult
import com.mapineda48.phonotrainer.core.network.client.Refusals
import java.io.IOException
import kotlin.coroutines.resumeWithException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.suspendCancellableCoroutine
import okhttp3.Call
import okhttp3.Callback
import okhttp3.Response

/** The answer to this call, whose body the caller reads and closes. Cancelling the coroutine cancels the call. */
internal suspend fun Call.await(): Response = suspendCancellableCoroutine { continuation ->
  continuation.invokeOnCancellation { cancel() }
  enqueue(
    object : Callback {
      override fun onResponse(call: Call, response: Response) {
        continuation.resume(response) { _, value, _ -> value.close() }
      }

      override fun onFailure(call: Call, e: IOException) {
        continuation.resumeWithException(e)
      }
    },
  )
}

/**
 * One JSON exchange: `Ok` with what [map] makes of a 2xx answer's body, `Refused` with the error envelope of any other,
 * `Failed` when no answer came or it was malformed. The body is read on OkHttp's thread, never on the caller's.
 */
internal suspend fun <T> Call.exchange(noAnswerAfterS: Int, map: (String) -> T): ApiResult<T> = try {
  suspendCancellableCoroutine { continuation ->
    continuation.invokeOnCancellation { cancel() }
    enqueue(
      object : Callback {
        override fun onResponse(call: Call, response: Response) {
          continuation.resumeWith(runCatching { response.use { resultOf(it, map) } })
        }

        override fun onFailure(call: Call, e: IOException) {
          continuation.resumeWithException(e)
        }
      },
    )
  }
} catch (e: CancellationException) {
  throw e
} catch (e: Exception) {
  ApiResult.Failed(Failures.toError(e, noAnswerAfterS))
}

private fun <T> resultOf(response: Response, map: (String) -> T): ApiResult<T> =
  if (response.isSuccessful) {
    ApiResult.Ok(map(response.body.string()), response.code)
  } else {
    Refusals.of(response.code, response.body.string(), response.header("Retry-After"))
  }
