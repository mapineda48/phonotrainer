"""The `phonotrainer.audit` logger: one terminal line per action that changes
what every device sees (server-contract 3.3, 6.11, 6.12, 6.13).

A finished analysis deleted from a phone, and a practice history reset that
became the current one, each print one line on stderr, in the terminal of
`phonotrainer ui`:

    Phone deletion: job <id> deleted by <phone name> (<short id>), request <8 characters>
    Practice history reset by phone <phone name> (<short id>)
    Practice history reset by the browser

The short id is the 12 characters `phonotrainer phone list` prints and
`phonotrainer phone revoke` accepts, so the operator can revoke that phone at
once. A line names no title, address, token, key or path.

Under uvicorn's logging configuration an INFO line of a logger it does not
configure is dropped, so the app's lifespan gives this logger its own stderr
handler (`install()`, in every mode) and keeps it out of the root logger's
handlers (`propagate = False`); `uninstall()` removes it at shutdown and gives
the logger back the propagation it had. Several apps in one process (the tests)
share the one handler.
"""

from __future__ import annotations

import logging
import sys
import threading

from .identity import clean_text

LOGGER_NAME = "phonotrainer.audit"
SHORT_ID_CHARS = 12                   # "dev_" and the first 8 characters
KEY_CHARS = 8                         # how much of a request key a line shows

audit_log = logging.getLogger(LOGGER_NAME)


class _StderrHandler(logging.StreamHandler):
    """Writes to whatever `sys.stderr` is when the line is written (a test's
    capture, or the terminal), not to the stream of the moment it was made."""

    def emit(self, record: logging.LogRecord) -> None:
        self.stream = sys.stderr
        super().emit(record)


_handler: _StderrHandler | None = None
_installed = 0
_propagate = True                     # the logger's propagation before install()
_lock = threading.Lock()


def install() -> None:
    """Give the audit logger its stderr handler (once per process; nested
    calls are counted)."""
    global _handler, _installed, _propagate
    with _lock:
        _installed += 1
        if _handler is None:
            _propagate = audit_log.propagate
            _handler = _StderrHandler()
            _handler.setLevel(logging.INFO)
            _handler.setFormatter(logging.Formatter("%(message)s"))
            audit_log.addHandler(_handler)
        audit_log.setLevel(logging.INFO)
        audit_log.propagate = False


def uninstall() -> None:
    """Undo one `install()`; the last one removes the handler and restores
    the logger's propagation."""
    global _handler, _installed
    with _lock:
        if _installed == 0:
            return
        _installed -= 1
        if _installed == 0 and _handler is not None:
            audit_log.removeHandler(_handler)
            audit_log.propagate = _propagate
            _handler = None


def short_id(device_id: str) -> str:
    """A phone's short id, as `phonotrainer phone list` prints it."""
    return device_id[:SHORT_ID_CHARS]


def _phone(name: str, device_id: str) -> str:
    return f"{clean_text(name)} ({short_id(device_id)})"


def deletion(job_id: str, outcome: str, name: str, device_id: str, key: str) -> None:
    """A phone's deletion of a finished analysis that reached the store:
    `outcome` is "deleted", "removed from the list" or "already gone"."""
    audit_log.info("Phone deletion: job %s %s by %s, request %s", job_id, outcome,
                   _phone(name, device_id), key[:KEY_CHARS])


def reset_by_phone(name: str, device_id: str) -> None:
    audit_log.info("Practice history reset by phone %s", _phone(name, device_id))


def reset_by_browser() -> None:
    audit_log.info("Practice history reset by the browser")
