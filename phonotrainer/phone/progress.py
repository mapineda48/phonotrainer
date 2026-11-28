"""Shared progress (server-contract 3.2, 4.7, 6.12, 6.13; S-24).

One practice history per computer and one Saved list per library, shared by
every paired phone and, once it adopts them, by the browser client:

- `PracticeHistory`: `progress.sqlite3` in the configuration directory (the
  history belongs to the computer, so a workspace switch neither resets nor
  splits it). Every answer and every baseline has a client-chosen UUID and a
  time on this computer's clock, so it counts once, and a reset clears exactly
  what was given before it, on every device.
- `SavedList`: `<workspace>/saved.json` (the list belongs to one library and
  anchors to its job ids). Last change wins, ties keep the item unsaved, and
  an unsave stays as a tombstone for 180 days so a device that was apart
  cannot bring an item back with an older save.
- `browser_router`: the loopback-only `GET`/`POST /api/progress/practice` of
  the browser client (6.13), with the `/ws/jobs` Origin rule and the JSON body
  rules applied before the body is read.

Both stores **fail closed**: a file that cannot be read, or that is not of the
shape and schema written here, is never recreated, overwritten, moved or
repaired; every route that needs it answers `503 store_unavailable` and the
server prints one warning per store and process. Only a missing file is
created, at the first write. Every device mirrors the computer's copy, so a
store that silently started again empty would empty every device.

Content is refused per item, never per request: an answer, a baseline or a
Saved change over a bound is left out and reported (`ignored`, `dropped`,
`not_shared`), because a client keeps a refused page and would send it again
forever. Only a malformed request (a defect a client avoids by checking its
own outbox) is `400 invalid_request`.
"""

from __future__ import annotations

import heapq
import json
import logging
import os
import re
import secrets
import sqlite3
import sys
import tempfile
import threading
import time
import uuid
from dataclasses import dataclass
from pathlib import Path
from typing import Annotated, Callable, Literal
from urllib.parse import urlparse

import anyio
from fastapi import APIRouter, Request
from pydantic import (BaseModel, ConfigDict, Field, StrictBool, StrictInt, StringConstraints,
                      model_validator)

from ..jobs import DONE, JobNotFound
from . import audit
from .access import is_loopback
from .bodies import parse_body, read_browser_json
from .config import ConfigDir, ConfigError
from .errors import NoStoreJSONResponse, PhoneError

log = logging.getLogger("phonotrainer.phone")

PROGRESS_FILE = "progress.sqlite3"
SAVED_FILE = "saved.json"
SCHEMA = "1"                          # meta.schema of progress.sqlite3
SAVED_FORMAT = 1                      # saved.json's "format"
BROWSER_FORMAT = 1                    # "shared_progress" in the browser's answers

MIN_AT = 1577836800                   # 2020-01-01T00:00:00Z: an earlier `at` is a defect
MAX_TALLY = 1_000_000                 # seen and correct of a baseline entry
MAX_TOTAL = 2_147_483_647             # every number in `totals`: a 32-bit client never overflows
MAX_ANSWERS_PER_REQUEST = 100
MAX_BASELINE_LABELS = 64
MAX_UNKNOWN_LABELS = 48               # well-formed labels the reference does not know
MAX_BASELINES = 10_000
MAX_ANSWER_ROWS = 200_000             # answers kept one by one after the current reset
FOLD_ROWS = 20_000                    # the oldest answers folded into `base` at the bound
MAX_SAVED_CHANGES = 80
MAX_SAVED = 5_000                     # saved entries per library
MAX_ENTRIES = 10_000                  # entries per library, tombstones included
MAX_ITEMS = 5_000                     # entries in an incremental answer; more: a full one
MAX_POSITION = 1_000_000
TOMBSTONE_TTL_S = 180 * 86400

LABEL_PATTERN = r"^[a-z][a-z0-9_]{0,39}$"
UUID_PATTERN = r"^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$"
JOB_ID_PATTERN = r"^\d{8}-\d{6}-[0-9a-f]{4}$"
LIBRARY_ID_PATTERN = r"^lib_[a-z0-9]{1,64}$"
LIST_ID_RE = re.compile(r"^[0-9a-f]{32}$")
CURSOR_RE = re.compile(r"^([0-9a-f]{32}):([0-9]{1,15})$")
LABEL_RE = re.compile(LABEL_PATTERN)
JOB_ID_RE = re.compile(JOB_ID_PATTERN)
# The cursor of a library that has no Saved list yet: a real list gets a random
# id, so a phone holding this one is answered with the full list once it exists.
NO_LIST_ID = "0" * 32

PRACTICE_WARNING = ("The shared practice history (progress.sqlite3) could not be read; it is "
                    "left untouched. Move it away to start a new one.")
SAVED_WARNING = ("The Saved list (saved.json) in the workspace could not be read; it is left "
                 "untouched. Move it away to start a new one.")

_SCHEMA_SQL = f"""
BEGIN;
CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT);
CREATE TABLE answer(id BLOB PRIMARY KEY, change TEXT NOT NULL, correct INTEGER NOT NULL,
                    at INTEGER NOT NULL);
CREATE INDEX answer_at ON answer(at);
CREATE TABLE baseline(id BLOB PRIMARY KEY, at INTEGER NOT NULL, stats TEXT NOT NULL,
                      counted INTEGER NOT NULL);
CREATE TABLE base(change TEXT PRIMARY KEY, seen INTEGER NOT NULL, correct INTEGER NOT NULL);
INSERT INTO meta(key, value) VALUES ('schema', '{SCHEMA}');
COMMIT;
"""
_TABLES = {"meta", "answer", "baseline", "base"}


class StoreUnavailable(RuntimeError):
    """A shared-progress store cannot be read (or written) right now."""


def unavailable() -> PhoneError:
    return PhoneError(503, "store_unavailable")


def reference_labels() -> set[str]:
    """Every change label of `build_reference()` (`labels`): always accepted."""
    from .. import report

    return set(report.PHENOMENON_LABEL)


@dataclass
class SharedProgressSettings:
    """What `create_app(shared_progress=…)` needs: where the practice history
    lives (None: the configuration directory of `config_dir()`) and the clock
    every `at` is read against."""

    config_dir: Path | None = None
    clock: Callable[[], float] = time.time

    def __post_init__(self) -> None:
        if self.config_dir is not None:
            self.config_dir = Path(self.config_dir)


# --- request bodies (the shapes of 4.7 and 6.12) -------------------------------------------

Label = Annotated[str, StringConstraints(pattern=LABEL_PATTERN)]
Uuid = Annotated[str, StringConstraints(pattern=UUID_PATTERN)]
At = Annotated[StrictInt, Field(ge=MIN_AT)]
Position = Annotated[StrictInt, Field(ge=0, le=MAX_POSITION)]


class Tally(BaseModel):
    model_config = ConfigDict(extra="ignore")

    seen: StrictInt = Field(ge=0, le=MAX_TALLY)
    correct: StrictInt = Field(ge=0, le=MAX_TALLY)

    @model_validator(mode="after")
    def _correct_within_seen(self) -> "Tally":
        if self.correct > self.seen:
            raise ValueError("correct cannot exceed seen")
        return self


class BaselineIn(BaseModel):
    model_config = ConfigDict(extra="ignore")

    id: Uuid
    at: At
    stats: dict[Label, Tally]

    @model_validator(mode="after")
    def _bounded(self) -> "BaselineIn":
        if len(self.stats) > MAX_BASELINE_LABELS:
            raise ValueError(f"a baseline holds at most {MAX_BASELINE_LABELS} labels")
        return self


class AnswerIn(BaseModel):
    model_config = ConfigDict(extra="ignore")

    id: Uuid
    change: Label
    correct: StrictBool
    at: At


class ResetIn(BaseModel):
    model_config = ConfigDict(extra="ignore")

    id: Uuid
    at: At


class PracticeBody(BaseModel):
    """The phone route's body (its reset travels in the signed query)."""

    model_config = ConfigDict(extra="ignore")

    baseline: BaselineIn | None = None
    answers: list[AnswerIn] | None = Field(None, max_length=MAX_ANSWERS_PER_REQUEST)


class BrowserPracticeBody(PracticeBody):
    """The browser route's body: no signature exists, so its reset is in the body."""

    reset: ResetIn | None = None


class SavedChangeIn(BaseModel):
    model_config = ConfigDict(extra="ignore")

    kind: Literal["short", "word"]
    job_id: Annotated[str, StringConstraints(pattern=JOB_ID_PATTERN)]
    segment: Position
    word: Position | None = None
    short_first_segment: Position
    change: Label | None = None
    saved: StrictBool
    at: At


class SavedBody(BaseModel):
    model_config = ConfigDict(extra="ignore")

    library_id: Annotated[str, StringConstraints(pattern=LIBRARY_ID_PATTERN)]
    cursor: str | None = None          # opaque; a malformed one is answered with the full list
    changes: list[SavedChangeIn] | None = Field(None, max_length=MAX_SAVED_CHANGES)


def canonical_uuid(text: str) -> uuid.UUID:
    return uuid.UUID(text)


# --- the practice history ------------------------------------------------------------------

@dataclass
class PracticeResult:
    server_time: int
    reset: dict | None
    totals: dict
    accepted: int
    ignored: int
    reset_applied: bool = False      # this request's reset became the current one

    def as_dict(self) -> dict:
        return {"server_time": self.server_time, "reset": self.reset, "totals": self.totals,
                "accepted": self.accepted, "ignored": self.ignored}


def _clamped(totals: dict[str, list[int]]) -> dict:
    return {change: {"seen": min(seen, MAX_TOTAL), "correct": min(correct, MAX_TOTAL)}
            for change, (seen, correct) in sorted(totals.items()) if seen > 0}


class PracticeHistory:
    """`progress.sqlite3`: the answers after the current reset, the baselines,
    the folded totals and the current reset (server-contract 3.2, 6.12).

    One connection, guarded by a lock, opened at the first request that needs
    the file; the file is created (through a temporary file, under the
    configuration directory's lock) only by a request that writes. A file that
    was replaced or deleted while the server runs is followed: the connection
    is reopened on the new file, or a deleted one starts again empty at the
    next write (spec D-64)."""

    def __init__(self, config: ConfigDir, clock: Callable[[], float],
                 labels: Callable[[], set[str]] = reference_labels) -> None:
        self.config = config
        self.path = config.path / PROGRESS_FILE
        self.clock = clock
        self.labels = labels
        # The bounds of 4.7 (attributes, so a test can make them small).
        self.max_answer_rows = MAX_ANSWER_ROWS
        self.fold_rows = FOLD_ROWS
        self.max_baselines = MAX_BASELINES
        self.max_unknown_labels = MAX_UNKNOWN_LABELS
        self._lock = threading.Lock()
        self._conn: sqlite3.Connection | None = None
        self._file: tuple[int, int] | None = None
        self._warned = False

    # --- the file --------------------------------------------------------------------
    def _refuse(self, conn: sqlite3.Connection | None = None, warn: bool = True) -> StoreUnavailable:
        if conn is not None:
            try:
                conn.close()
            except sqlite3.Error:
                pass
        if warn and not self._warned:
            self._warned = True
            log.warning(PRACTICE_WARNING)
        return StoreUnavailable(PROGRESS_FILE)

    def _identity(self) -> tuple[int, int] | None:
        try:
            st = os.stat(self.path)
        except FileNotFoundError:
            return None
        except OSError:
            raise self._refuse() from None
        return (st.st_dev, st.st_ino)

    def _connection(self, create: bool) -> sqlite3.Connection | None:
        """The open connection; None when the file does not exist and `create`
        is false. Raises StoreUnavailable for a file that cannot be used."""
        identity = self._identity()
        if self._conn is not None:
            if identity is not None and identity == self._file:
                return self._conn
            self.close()
        if identity is None:
            if not create:
                return None
            self._create()
            identity = self._identity()
            if identity is None:
                raise self._refuse(warn=False)
        conn = self._open_existing()
        self._conn, self._file = conn, identity
        return conn

    def _open_existing(self) -> sqlite3.Connection:
        """Open the file read-write without ever creating it, and check its
        tables and schema. Nothing is written to a file that fails the check."""
        uri = self.path.resolve().as_uri() + "?mode=rw"
        try:
            conn = sqlite3.connect(uri, uri=True, timeout=5.0, isolation_level=None,
                                   check_same_thread=False)
        except sqlite3.Error:
            raise self._refuse() from None
        try:
            tables = {row[0] for row in
                      conn.execute("SELECT name FROM sqlite_master WHERE type = 'table'")}
            if not _TABLES <= tables:
                raise self._refuse(conn)
            row = conn.execute("SELECT value FROM meta WHERE key = 'schema'").fetchone()
            if row is None or str(row[0]) != SCHEMA:
                raise self._refuse(conn)
        except sqlite3.Error:
            raise self._refuse(conn) from None
        return conn

    def _create(self) -> None:
        """A new, empty history: built in a temporary file and moved into place
        while holding the configuration directory's lock, so two servers on one
        computer never race to create it."""
        try:
            with self.config.locked():
                if self.path.exists():
                    return
                fd, tmp = tempfile.mkstemp(dir=self.config.path, prefix=f".{PROGRESS_FILE}.",
                                           suffix=".tmp")
                os.close(fd)
                try:
                    if sys.platform != "win32":
                        os.chmod(tmp, 0o600)
                    conn = sqlite3.connect(tmp, isolation_level=None)
                    try:
                        conn.executescript(_SCHEMA_SQL)
                    finally:
                        conn.close()
                    os.replace(tmp, self.path)
                except BaseException:
                    Path(tmp).unlink(missing_ok=True)
                    raise
        except (OSError, sqlite3.Error, ConfigError):
            log.warning("The shared practice history (progress.sqlite3) could not be created.")
            raise StoreUnavailable(PROGRESS_FILE) from None

    def close(self) -> None:
        """Let go of the connection (the caller holds the lock)."""
        conn, self._conn, self._file = self._conn, None, None
        if conn is not None:
            try:
                conn.close()
            except sqlite3.Error:
                pass

    def shutdown(self) -> None:
        """At the app's shutdown: the file is closed until the next request."""
        with self._lock:
            self.close()

    # --- the exchange ------------------------------------------------------------------
    def read(self) -> PracticeResult:
        return self.apply(None, None, [])

    def apply(self, reset: tuple[str, int] | None, baseline: BaselineIn | None,
              answers: list[AnswerIn]) -> PracticeResult:
        """Apply a reset, then a baseline, then answers (6.12 rules 1 to 4), in
        one transaction, and answer with the totals."""
        now = int(self.clock())
        writes = reset is not None or baseline is not None or bool(answers)
        with self._lock:
            conn = self._connection(create=writes)
            if conn is None:
                return PracticeResult(now, None, {}, 0, 0)
            try:
                conn.execute("BEGIN IMMEDIATE" if writes else "BEGIN")
                try:
                    result = self._apply(conn, now, reset, baseline, answers)
                    conn.execute("COMMIT")
                except BaseException:
                    if conn.in_transaction:
                        conn.execute("ROLLBACK")
                    raise
            except (sqlite3.Error, ValueError, TypeError) as exc:
                # A busy database (another server on this computer) is only
                # transient; anything else means the file is not what this
                # server wrote, and it stays as it is.
                busy = isinstance(exc, sqlite3.OperationalError) and (
                    "locked" in str(exc) or "busy" in str(exc))
                self.close()
                raise self._refuse(warn=not busy) from None
            return result

    def _apply(self, conn: sqlite3.Connection, now: int, reset: tuple[str, int] | None,
               baseline: BaselineIn | None, answers: list[AnswerIn]) -> PracticeResult:
        meta = dict(conn.execute("SELECT key, value FROM meta").fetchall())
        current = None
        if meta.get("reset_at") is not None:
            current = {"id": meta.get("reset_id"), "at": int(meta["reset_at"])}
        reset_applied = False
        if reset is not None:
            reset_id, reset_at = str(canonical_uuid(reset[0])), min(int(reset[1]), now)
            if current is None or reset_at > current["at"]:
                conn.execute("DELETE FROM answer WHERE at <= ?", (reset_at,))
                conn.execute("UPDATE baseline SET counted = 0 WHERE counted = 1 AND at <= ?",
                             (reset_at,))
                base_through = meta.get("base_through")
                if base_through is not None and int(base_through) <= reset_at:
                    conn.execute("DELETE FROM base")
                    conn.execute("DELETE FROM meta WHERE key = 'base_through'")
                _set_meta(conn, "reset_id", reset_id)
                _set_meta(conn, "reset_at", str(reset_at))
                current = {"id": reset_id, "at": reset_at}
                reset_applied = True
        cleared_through = current["at"] if current is not None else None
        totals = self._totals(conn)
        known = self.labels()
        unknown = {label for label in totals if label not in known}

        def admit(label: str) -> bool:
            if label in known or label in unknown:
                return True
            if len(unknown) >= self.max_unknown_labels:
                return False
            unknown.add(label)
            return True

        def add(label: str, seen: int, correct: int) -> None:
            entry = totals.setdefault(label, [0, 0])
            entry[0] += seen
            entry[1] += correct

        accepted = ignored = 0
        if baseline is not None:
            baseline_id = canonical_uuid(baseline.id).bytes
            at = min(baseline.at, now)
            known_id = conn.execute("SELECT 1 FROM baseline WHERE id = ?",
                                    (baseline_id,)).fetchone()
            kept = conn.execute("SELECT COUNT(*) FROM baseline").fetchone()[0]
            if (known_id is not None or (cleared_through is not None and at <= cleared_through)
                    or kept >= self.max_baselines):
                ignored += 1
            else:
                stats = {}
                for label, tally in sorted(baseline.stats.items()):
                    if tally.seen == 0 or not admit(label):
                        continue              # an entry over the label bound is left out
                    stats[label] = {"seen": tally.seen, "correct": tally.correct}
                conn.execute("INSERT INTO baseline(id, at, stats, counted) VALUES (?, ?, ?, 1)",
                             (baseline_id, at, json.dumps(stats, separators=(",", ":"))))
                for label, tally in stats.items():
                    add(label, tally["seen"], tally["correct"])
                accepted += 1
        for answer in answers:
            answer_id = canonical_uuid(answer.id).bytes
            at = min(answer.at, now)
            if cleared_through is not None and at <= cleared_through:
                ignored += 1                  # given before the current reset
                continue
            if conn.execute("SELECT 1 FROM answer WHERE id = ?", (answer_id,)).fetchone():
                ignored += 1                  # counted once, whoever sends it again
                continue
            if not admit(answer.change):
                ignored += 1
                continue
            conn.execute("INSERT INTO answer(id, change, correct, at) VALUES (?, ?, ?, ?)",
                         (answer_id, answer.change, int(answer.correct), at))
            add(answer.change, 1, int(answer.correct))
            accepted += 1
        if accepted:
            self._fold(conn)
        return PracticeResult(now, current, _clamped(totals), accepted, ignored, reset_applied)

    @staticmethod
    def _totals(conn: sqlite3.Connection) -> dict[str, list[int]]:
        """Rule 6: the answers kept, the counted baselines and `base`."""
        totals: dict[str, list[int]] = {}

        def add(label, seen, correct) -> None:
            entry = totals.setdefault(str(label), [0, 0])
            entry[0] += int(seen or 0)
            entry[1] += int(correct or 0)

        for label, seen, correct in conn.execute(
                "SELECT change, COUNT(*), SUM(correct) FROM answer GROUP BY change"):
            add(label, seen, correct)
        for label, seen, correct in conn.execute("SELECT change, seen, correct FROM base"):
            add(label, seen, correct)
        for (stats,) in conn.execute("SELECT stats FROM baseline WHERE counted = 1"):
            try:
                entries = json.loads(stats)
            except (TypeError, ValueError):
                continue
            if not isinstance(entries, dict):
                continue
            for label, tally in entries.items():
                if isinstance(tally, dict):
                    seen, correct = tally.get("seen"), tally.get("correct")
                    if type(seen) is int and type(correct) is int:
                        add(label, seen, correct)
        return totals

    def _fold(self, conn: sqlite3.Connection) -> None:
        """At the bound, the oldest answers become per-change totals in `base`
        and their ids are forgotten (4.7)."""
        rows = conn.execute("SELECT COUNT(*) FROM answer").fetchone()[0]
        while rows > self.max_answer_rows:
            oldest = ("SELECT id, change, correct, at FROM answer ORDER BY at, id LIMIT ?")
            folded = conn.execute(
                f"SELECT change, COUNT(*), SUM(correct), MAX(at) FROM ({oldest}) GROUP BY change",
                (self.fold_rows,)).fetchall()
            if not folded:
                break
            for label, seen, correct, _ in folded:
                conn.execute(
                    "INSERT INTO base(change, seen, correct) VALUES (?, ?, ?) "
                    "ON CONFLICT(change) DO UPDATE SET seen = base.seen + excluded.seen, "
                    "correct = base.correct + excluded.correct", (label, seen, correct))
            newest = max(row[3] for row in folded)
            conn.execute(f"DELETE FROM answer WHERE id IN (SELECT id FROM ({oldest}))",
                         (self.fold_rows,))
            through = conn.execute("SELECT value FROM meta WHERE key = 'base_through'").fetchone()
            if through is not None:
                newest = max(newest, int(through[0]))
            _set_meta(conn, "base_through", str(newest))
            rows = conn.execute("SELECT COUNT(*) FROM answer").fetchone()[0]


def _set_meta(conn: sqlite3.Connection, key: str, value: str) -> None:
    conn.execute("INSERT INTO meta(key, value) VALUES (?, ?) "
                 "ON CONFLICT(key) DO UPDATE SET value = excluded.value", (key, value))


# --- the Saved list ------------------------------------------------------------------------

ITEM_FIELDS = ("kind", "job_id", "segment", "word", "short_first_segment", "change", "saved",
               "at")


def entry_key(item: dict) -> str:
    """`<kind>:<job id>:<segment>:<word, or - when null>` (server-contract 3.2)."""
    word = "-" if item["word"] is None else str(item["word"])
    return f"{item['kind']}:{item['job_id']}:{item['segment']}:{word}"


def _is_int(value) -> bool:
    return type(value) is int


def _valid_entry(key: str, entry, list_version: int) -> bool:
    if not isinstance(entry, dict):
        return False
    position = (lambda v: _is_int(v) and 0 <= v <= MAX_POSITION)
    try:
        return (entry.get("kind") in ("short", "word")
                and isinstance(entry.get("job_id"), str) and bool(JOB_ID_RE.match(entry["job_id"]))
                and position(entry.get("segment"))
                and (entry.get("word") is None or position(entry.get("word")))
                and position(entry.get("short_first_segment"))
                and (entry.get("change") is None
                     or (isinstance(entry.get("change"), str)
                         and bool(LABEL_RE.match(entry["change"]))))
                and isinstance(entry.get("saved"), bool)
                and _is_int(entry.get("at"))
                and _is_int(entry.get("version")) and 1 <= entry["version"] <= list_version
                and key == entry_key(entry))
    except (KeyError, TypeError):
        return False


def _public(entry: dict) -> dict:
    return {name: entry[name] for name in ITEM_FIELDS}


class SavedList:
    """`<workspace>/saved.json` (server-contract 3.2, 6.12 rule 5).

    Read again whenever the file changed on disk, written atomically
    (temporary file and `os.replace`) under an in-process lock, by the server
    only. `list_id` and `version` form the opaque cursor `<list_id>:<version>`,
    so a list that was deleted, recreated or restored from an older copy is
    never mistaken for the one a phone last read."""

    def __init__(self, store, clock: Callable[[], float]) -> None:
        self.store = store
        self.path = Path(store.root) / SAVED_FILE
        self.clock = clock
        self._lock = threading.Lock()
        self._cache: tuple[tuple[int, int, int], dict] | None = None
        self._warned = False

    # --- the file --------------------------------------------------------------------
    def _refuse(self) -> StoreUnavailable:
        if not self._warned:
            self._warned = True
            log.warning(SAVED_WARNING)
        return StoreUnavailable(SAVED_FILE)

    def _load(self) -> dict | None:
        """The list, or None when the file does not exist."""
        try:
            st = os.stat(self.path)
        except FileNotFoundError:
            self._cache = None
            return None
        except OSError:
            raise self._refuse() from None
        stamp = (st.st_mtime_ns, st.st_size, st.st_ino)
        if self._cache is not None and self._cache[0] == stamp:
            return self._cache[1]
        try:
            data = json.loads(self.path.read_text(encoding="utf-8"))
        except FileNotFoundError:
            self._cache = None
            return None
        except (OSError, ValueError, UnicodeDecodeError):
            raise self._refuse() from None
        if not self._valid(data):
            raise self._refuse()
        data.setdefault("format", SAVED_FORMAT)
        self._cache = (stamp, data)
        return data

    @staticmethod
    def _valid(data) -> bool:
        if not isinstance(data, dict) or data.get("format", SAVED_FORMAT) != SAVED_FORMAT:
            return False
        version, pruned = data.get("version"), data.get("pruned_through")
        if not (isinstance(data.get("list_id"), str) and LIST_ID_RE.match(data["list_id"])
                and _is_int(version) and version >= 0
                and _is_int(pruned) and 0 <= pruned <= version
                and isinstance(data.get("entries"), dict)):
            return False
        return all(_valid_entry(key, entry, version) for key, entry in data["entries"].items())

    def _write(self, data: dict) -> None:
        self.path.parent.mkdir(parents=True, exist_ok=True)
        fd, tmp = tempfile.mkstemp(dir=self.path.parent, prefix=f".{SAVED_FILE}.", suffix=".tmp")
        try:
            with os.fdopen(fd, "w", encoding="utf-8") as fh:
                json.dump(data, fh, ensure_ascii=False, separators=(",", ":"))
                fh.write("\n")
                fh.flush()
                os.fsync(fh.fileno())
            if sys.platform != "win32":
                os.chmod(tmp, 0o644)
            _replace(tmp, self.path)
        except BaseException:
            self._cache = None
            Path(tmp).unlink(missing_ok=True)
            raise
        st = os.stat(self.path)
        self._cache = ((st.st_mtime_ns, st.st_size, st.st_ino), data)

    @staticmethod
    def _new_list() -> dict:
        return {"format": SAVED_FORMAT, "list_id": secrets.token_hex(16), "version": 0,
                "pruned_through": 0, "entries": {}}

    # --- pruning ------------------------------------------------------------------------
    @staticmethod
    def _drop(data: dict, keys) -> None:
        for key in keys:
            entry = data["entries"].pop(key)
            if not entry["saved"]:
                data["pruned_through"] = max(data["pruned_through"], entry["version"])

    def _expire(self, data: dict, now: int) -> bool:
        """Tombstones older than 180 days go (each advances `pruned_through`,
        so a cursor older than it gets a full list)."""
        horizon = now - TOMBSTONE_TTL_S
        old = [key for key, entry in data["entries"].items()
               if not entry["saved"] and entry["at"] < horizon]
        self._drop(data, old)
        return bool(old)

    # --- the exchange ------------------------------------------------------------------
    def within_job(self, change: SavedChangeIn) -> bool:
        """Is the change for a finished job of this library, at a position the
        job has? A job without a summary is held to the shape bound only."""
        try:
            job = self.store.get(change.job_id)
        except JobNotFound:
            return False
        if job.status != DONE:
            return False
        if change.short_first_segment > change.segment:
            return False
        summary = job.summary if isinstance(job.summary, dict) else {}
        segments, words = summary.get("segments"), summary.get("words")
        if _is_int(segments) and not (change.segment < segments
                                      and change.short_first_segment < segments):
            return False
        if change.word is not None and _is_int(words) and not change.word < words:
            return False
        return True

    def exchange(self, cursor: str | None, changes: list[SavedChangeIn]) -> dict:
        """Apply this request's changes (last change wins, ties keep the item
        unsaved) and answer with what changed after `cursor`."""
        now = int(self.clock())
        with self._lock:
            data = self._load()
            changed = data is not None and self._expire(data, now)
            dropped, not_shared, outvoted = [], [], []
            saved_count = (sum(1 for e in data["entries"].values() if e["saved"])
                           if data is not None else 0)
            tombstones: list | None = None
            for change in changes:
                sent = change.model_dump()
                item = {**sent, "at": min(change.at, now)}
                if not self.within_job(change):
                    dropped.append(sent)
                    continue
                if data is None:
                    data = self._new_list()
                key = entry_key(item)
                current = data["entries"].get(key)
                if current is not None:
                    if all(current[name] == item[name] for name in ITEM_FIELDS):
                        continue                          # the same change again
                    # rule 5: later, or equal and an unsave (whatever the stored state)
                    wins = item["at"] > current["at"] or (
                        item["at"] == current["at"] and not item["saved"])
                    if not wins:
                        outvoted.append(key)              # the stored entry is newer
                        continue
                becomes_saved = item["saved"] and (current is None or not current["saved"])
                if becomes_saved and saved_count >= MAX_SAVED:
                    not_shared.append(sent)
                    continue
                if becomes_saved:
                    saved_count += 1
                elif current is not None and current["saved"] and not item["saved"]:
                    saved_count -= 1
                data["version"] += 1
                data["entries"][key] = {**item, "version": data["version"]}
                changed = True
                if current is None and len(data["entries"]) > MAX_ENTRIES:
                    if tombstones is None:
                        tombstones = [(e["at"], e["version"], k)
                                      for k, e in data["entries"].items() if not e["saved"]]
                        heapq.heapify(tombstones)
                    while len(data["entries"]) > MAX_ENTRIES and tombstones:
                        _, version, victim = heapq.heappop(tombstones)
                        entry = data["entries"].get(victim)
                        if victim == key or entry is None or entry["saved"] \
                                or entry["version"] != version:
                            continue                      # kept, or changed since
                        self._drop(data, [victim])
                if tombstones is not None and not item["saved"]:
                    heapq.heappush(tombstones, (item["at"], data["version"], key))
            if changed and data is not None:
                try:
                    self._write(data)
                except OSError:
                    log.warning("The Saved list (saved.json) could not be written.")
                    raise StoreUnavailable(SAVED_FILE) from None
            return self._answer(data, cursor, dropped, not_shared, outvoted)

    @staticmethod
    def _answer(data: dict | None, cursor: str | None, dropped: list, not_shared: list,
                outvoted: list) -> dict:
        entries = data["entries"] if data is not None else {}
        list_id = data["list_id"] if data is not None else NO_LIST_ID
        version = data["version"] if data is not None else 0
        pruned = data["pruned_through"] if data is not None else 0
        match = CURSOR_RE.match(cursor) if isinstance(cursor, str) else None
        full = (match is None or match[1] != list_id or int(match[2]) > version
                or int(match[2]) < pruned)
        if not full:
            since = int(match[2])
            after = [entry for entry in entries.values() if entry["version"] > since]
            if len(after) > MAX_ITEMS:
                full = True
            else:
                # A change that lost to a newer one gets the winner back, so the
                # phone that sent it learns the item's state.
                seen = {entry_key(entry) for entry in after}
                after += [entries[key] for key in dict.fromkeys(outvoted)
                          if key in entries and key not in seen]
                items = sorted(after, key=lambda entry: entry["version"])
        if full:
            items = sorted((entry for entry in entries.values() if entry["saved"]),
                           key=lambda entry: entry["version"])
        return {"cursor": f"{list_id}:{version}", "full": full,
                "items": [_public(entry) for entry in items],
                "dropped": dropped, "not_shared": not_shared}

    # --- jobs that go away -----------------------------------------------------------------
    def forget(self, keep: Callable[[str], bool]) -> None:
        """Remove the entries of every job `keep` refuses. A store that cannot
        be read is left alone."""
        with self._lock:
            try:
                data = self._load()
            except StoreUnavailable:
                return
            if data is None:
                return
            gone = [key for key, entry in data["entries"].items() if not keep(entry["job_id"])]
            if not gone:
                return
            for key in gone:
                del data["entries"][key]
            try:
                self._write(data)
            except OSError:
                log.warning("The Saved list (saved.json) could not be written.")

    def on_store_event(self, event: str, job_id: str) -> None:
        """The job store's listener: a deleted job's entries go at once, so they
        are never accepted again (spec F-09-AC6)."""
        if event == "deleted":
            self.forget(lambda other: other != job_id)

    def sweep(self) -> None:
        """At start: the entries of jobs that disappeared while the server was off."""
        existing = {job.id for job in self.store.list()}
        self.forget(lambda job_id: job_id in existing)


def _replace(source: str, target: Path) -> None:
    """os.replace, retried briefly on Windows while another process has the
    target open (a reader, an antivirus scan)."""
    tries = 20 if sys.platform == "win32" else 1
    for attempt in range(tries):
        try:
            os.replace(source, target)
            return
        except PermissionError:
            if attempt == tries - 1:
                raise
            time.sleep(0.05)


# --- both stores, for one app ----------------------------------------------------------------

class SharedProgress:
    """The practice history and the current library's Saved list of one app.
    Building it touches no file; the lifespan starts the job listener."""

    def __init__(self, settings: SharedProgressSettings, store) -> None:
        self.settings = settings
        self.clock = settings.clock
        self.config = ConfigDir(settings.config_dir)
        self.practice = PracticeHistory(self.config, self.clock)
        self.saved = SavedList(store, self.clock)
        self.store = store
        self._unsubscribe: Callable[[], None] | None = None

    def start(self) -> None:
        self._unsubscribe = self.store.subscribe(self.saved.on_store_event)
        try:
            self.saved.sweep()
        except Exception:                             # noqa: BLE001 — never stop the start
            log.exception("Could not check the Saved list against the library.")

    def stop(self) -> None:
        if self._unsubscribe is not None:
            self._unsubscribe()
            self._unsubscribe = None
        self.practice.shutdown()


# --- the browser client's routes (6.13) --------------------------------------------------------

browser_router = APIRouter(default_response_class=NoStoreJSONResponse)
BROWSER_PATH = "/api/progress/practice"


def _browser_checks(request: Request) -> None:
    """Loopback only, in every mode; an `Origin`, when present, must name this
    computer or the host the request was sent to (the `/ws/jobs` rule)."""
    if not is_loopback((request.scope.get("client") or (None,))[0]):
        raise PhoneError(403, "lan_forbidden")
    origin = request.headers.get("origin")
    if origin is not None:
        try:
            host = urlparse(origin).hostname
        except ValueError:
            host = None
        if host is None or (host not in ("localhost", "127.0.0.1", "::1")
                            and host != request.url.hostname):
            raise PhoneError(403, "cross_origin")


def _progress(request: Request) -> SharedProgress:
    return request.app.state.progress


def _browser_answer(result: PracticeResult) -> dict:
    return {"shared_progress": BROWSER_FORMAT, **result.as_dict()}


@browser_router.get(BROWSER_PATH)
async def browser_practice(request: Request) -> dict:
    """The shared totals (only reads; no file is created)."""
    _browser_checks(request)
    try:
        result = await anyio.to_thread.run_sync(_progress(request).practice.read)
    except StoreUnavailable:
        raise unavailable() from None
    return _browser_answer(result)


@browser_router.post(BROWSER_PATH)
async def browser_share_practice(request: Request) -> dict:
    """Add the browser's answers (or its baseline, or its reset) and read the
    totals. The reset is in the body here: there is no signature to cover a
    query."""
    _browser_checks(request)
    raw = await read_browser_json(request)
    _, body = parse_body(raw, BrowserPracticeBody)
    reset = (body.reset.id, body.reset.at) if body.reset is not None else None
    practice = _progress(request).practice
    try:
        result = await anyio.to_thread.run_sync(practice.apply, reset, body.baseline,
                                                body.answers or [])
    except StoreUnavailable:
        raise unavailable() from None
    if result.reset_applied:
        audit.reset_by_browser()
    return _browser_answer(result)
