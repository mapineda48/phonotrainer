"""JSON request bodies read under the body rules (server-contract 4.7, 6.13).

`PhoneAccessMiddleware` refuses a phone JSON route's body before the route
runs when it declares no length or more than 16 KiB; the routes below read it
bounded all the same, so a body longer than declared is never read past the
limit. The browser's progress route has no middleware in front of it (it is
not a phone path, and with phone access off there is none at all), so
`read_browser_json` applies the same rules itself before reading: a Pydantic
body parameter would read the whole body before any check.
"""

from __future__ import annotations

import json

from fastapi import Request
from pydantic import BaseModel, ValidationError

from . import MAX_JSON_BYTES
from .errors import PhoneError


def _closing(status: int, code: str, detail: str | None = None) -> PhoneError:
    """A refusal sent before the body was read: the connection closes after it."""
    return PhoneError(status, code, detail, headers={"Connection": "close"})


async def read_bounded(request: Request, limit: int = MAX_JSON_BYTES) -> bytes:
    """At most `limit` bytes of the body; `413 too_large` as soon as the stream
    holds more (nothing past the chunk that crosses the limit is read)."""
    body = bytearray()
    async for chunk in request.stream():
        body += chunk
        if len(body) > limit:
            raise _closing(413, "too_large")
    return bytes(body)


async def read_browser_json(request: Request) -> bytes:
    """The browser route's body rules, before reading: no `Transfer-Encoding`
    and a `Content-Length` (`411`), at most 16 KiB (`413`), and
    `Content-Type: application/json` (`415`)."""
    headers = request.headers
    if "transfer-encoding" in headers:
        raise _closing(411, "length_required")
    lengths = headers.getlist("content-length")
    if not lengths:
        raise _closing(411, "length_required")
    if len(lengths) > 1 or not lengths[0].strip().isdigit():
        raise _closing(400, "invalid_request", "Content-Length is malformed.")
    if int(lengths[0]) > MAX_JSON_BYTES:
        raise _closing(413, "too_large")
    media_type = headers.get("content-type", "").split(";", 1)[0].strip().lower()
    if media_type != "application/json":
        raise _closing(415, "unsupported_type", "The body must be JSON (application/json).")
    return await read_bounded(request)


def parse_body(raw: bytes, model: type[BaseModel]) -> tuple[dict, BaseModel]:
    """The body as a JSON object and as `model`; `400 invalid_request` otherwise."""
    try:
        data = json.loads(raw) if raw else None
    except (ValueError, UnicodeDecodeError, RecursionError):   # nesting deeper than the parser
        data = None
    if not isinstance(data, dict):
        raise PhoneError(400, "invalid_request", "The body must be a JSON object.")
    try:
        return data, model.model_validate(data)
    except ValidationError:
        raise PhoneError(400, "invalid_request") from None
