"""Shared progress (server-contract 3.2, 4.7, 6.12, 6.13; S-24, S-21).

One practice history per computer (`progress.sqlite3` in the configuration
directory) and one Saved list per library (`<workspace>/saved.json`), shared
through signed phone routes and the browser's loopback-only routes. Every
answer and baseline counts once, a reset clears what was given before it on
every device, the Saved list is last-change-wins with tombstones, content over
a bound is refused item by item, and a store that cannot be read is never
recreated or overwritten.
"""

import asyncio
import getpass
import hashlib
import json
import logging.config
import os
import re
import sqlite3
import stat
import sys
import tempfile
from contextlib import contextmanager
from pathlib import Path

import pytest
import uvicorn
from conftest import (enable_phone_access, fake_analyze, lan, loopback, paired_client,
                      wait_until)
from fastapi.testclient import TestClient
from phone_fixtures import PT1Auth, asgi_call, sign_header

from phonotrainer.jobs import JobStore
from phonotrainer.phone import progress as progress_mod
from phonotrainer.phone.audit import short_id
from phonotrainer.phone.config import ConfigDir
from phonotrainer.phone.progress import (LABEL_PATTERN, MAX_BASELINE_LABELS, MAX_UNKNOWN_LABELS,
                                         SharedProgressSettings, entry_key, reference_labels)
from phonotrainer.phone.settings import PhoneSettings
from phonotrainer.server import build_reference, create_app

T0 = 1791622800                 # FakeClock's start
MIB = 1024 * 1024
BROWSER = "/api/progress/practice"
JSON_HEADERS = {"Content-Type": "application/json"}


def uid(n: int, group: str = "a") -> str:
    return f"00000000-0000-4000-8000-{group}{n:011x}"


def answer(n: int, change: str = "flapping", correct: bool = True, at: int = T0 - 100,
           group: str = "a") -> dict:
    return {"id": uid(n, group), "change": change, "correct": correct, "at": at}


def baseline(n: int, stats: dict, at: int = T0 - 500) -> dict:
    return {"id": uid(n, "b"), "at": at,
            "stats": {k: {"seen": v[0], "correct": v[1]} for k, v in stats.items()}}


def sha(body: bytes) -> str:
    return hashlib.sha256(body).hexdigest()


def practice_target(body: bytes, reset: tuple[str, int] | None = None) -> str:
    query = f"reset_id={reset[0]}&reset_at={reset[1]}&" if reset else ""
    return f"/api/phone/progress/practice?{query}body_sha256={sha(body)}"


def compact(payload: dict) -> bytes:
    """JSON as a phone sends it."""
    return json.dumps(payload, separators=(",", ":")).encode()


def share(client, payload: dict | None = None, reset=None):
    body = compact(payload or {})
    return client.post(practice_target(body, reset), content=body, headers=JSON_HEADERS)


def totals(resp) -> dict:
    assert resp.status_code == 200, resp.text
    return {k: (v["seen"], v["correct"]) for k, v in resp.json()["totals"].items()}


def exchange(client, app, changes=(), cursor=None, library_id=None):
    payload = {"library_id": library_id or app.state.phone.library_id, "cursor": cursor,
               "changes": list(changes)}
    body = compact(payload)
    return client.post(f"/api/phone/progress/saved?body_sha256={sha(body)}", content=body,
                       headers=JSON_HEADERS)


def change(job_id: str, segment: int = 0, word: int | None = 0, saved: bool = True,
           at: int = T0 - 100, kind: str = "word", first: int | None = None,
           label: str | None = "flapping") -> dict:
    return {"kind": kind, "job_id": job_id, "segment": segment, "word": word,
            "short_first_segment": segment if first is None else first, "change": label,
            "saved": saved, "at": at}


def browser_post(client, payload: dict, **headers):
    return client.post(BROWSER, content=json.dumps(payload).encode(),
                       headers={**JSON_HEADERS, **headers})


@pytest.fixture
def media(tmp_path):
    path = tmp_path / "clip.wav"
    path.write_bytes(b"RIFF fake media")
    return path


def finished(store, media) -> str:
    job = store.create(media)
    wait_until(lambda: store.get(job.id).status == "done")
    return job.id


def progress_file(config: Path) -> Path:
    return config / "progress.sqlite3"


@contextmanager
def db(config: Path):
    """The history's database, opened beside the server's own connection."""
    conn = sqlite3.connect(progress_file(config))
    try:
        with conn:
            yield conn
    finally:
        conn.close()


# --- the practice history: the merge rules (6.12) ----------------------------------------------

def test_every_reference_label_is_always_accepted():
    """A drift guard: a new label in the reference can never be refused."""
    labels = build_reference()["labels"]
    assert set(labels) == reference_labels()
    assert set(build_reference()["practice"]) <= set(labels)
    assert all(re.fullmatch(LABEL_PATTERN, label) for label in labels)
    assert len(labels) + MAX_UNKNOWN_LABELS <= MAX_BASELINE_LABELS == 64


def test_two_clients_add_up(phone_app, paired, fake_clock):
    signing, _, _ = paired
    other, _ = paired_client(phone_app, fake_clock, name="Pixel 7")
    first = share(signing, {"answers": [answer(1), answer(2, correct=False)]})
    assert first.json()["accepted"] == 2 and first.json()["ignored"] == 0
    assert first.json()["reset"] is None and first.json()["server_time"] == T0
    both = share(other, {"answers": [answer(3), answer(4, "linking", False)]})
    assert totals(both) == {"flapping": (3, 2), "linking": (1, 0)}
    assert totals(share(signing)) == totals(both)               # `{}` only reads
    assert set(both.json()) == {"server_time", "reset", "totals", "accepted", "ignored"}
    # the browser on this computer reads the same history
    seen = loopback(phone_app).get(BROWSER).json()
    assert seen["shared_progress"] == 1
    assert {k: (v["seen"], v["correct"]) for k, v in seen["totals"].items()} == totals(both)


def test_each_answer_and_baseline_counts_once(phone_app, paired, fake_clock):
    signing, _, _ = paired
    other, _ = paired_client(phone_app, fake_clock, name="Pixel 7")
    assert share(signing, {"baseline": baseline(1, {"flapping": (10, 7)})}).json()["accepted"] == 1
    share(signing, {"answers": [answer(1)]})
    again = share(other, {"answers": [answer(1), answer(1)]})      # a resend, from anyone
    assert again.json()["accepted"] == 0 and again.json()["ignored"] == 2
    resent = share(signing, {"baseline": baseline(1, {"flapping": (10, 7)})})
    assert resent.json()["ignored"] == 1
    # a phone restored from a backup builds a baseline under the same id
    restored = share(other, {"baseline": baseline(1, {"flapping": (99, 99), "linking": (5, 5)},
                                                  at=T0 - 10)})
    assert restored.json() == {**restored.json(), "accepted": 0, "ignored": 1}
    assert totals(restored) == {"flapping": (11, 8)}


def test_a_reset_clears_what_was_given_before_it(phone_app, paired, fake_clock):
    """F-17-AC8, server side: an answer given before the reset but arriving
    after it is cleared; one given after it counts, whichever device."""
    signing, _, _ = paired
    other, _ = paired_client(phone_app, fake_clock, name="Pixel 7")
    share(signing, {"baseline": baseline(1, {"linking": (4, 4)}, at=T0 - 300)})
    share(signing, {"answers": [answer(1, at=T0 - 200), answer(2, at=T0 - 50)]})
    reset = (uid(1, "c"), T0 - 100)
    cleared = share(other, reset=reset)
    assert cleared.json()["reset"] == {"id": uid(1, "c"), "at": T0 - 100}
    assert totals(cleared) == {"flapping": (1, 1)}              # the baseline stopped counting
    late = share(signing, {"answers": [answer(3, at=T0 - 150), answer(4, at=T0 - 10)]})
    assert late.json()["accepted"] == 1 and late.json()["ignored"] == 1
    assert totals(late) == {"flapping": (2, 2)}
    # a baseline dated before the reset is not added either
    assert share(other, {"baseline": baseline(2, {"linking": (1, 1)}, at=T0 - 120)}) \
        .json()["ignored"] == 1


def test_a_reset_not_later_than_the_current_one_changes_nothing(phone_app, paired):
    signing, _, _ = paired
    share(signing, reset=(uid(1, "c"), T0 - 100))
    share(signing, {"answers": [answer(1, at=T0 - 90)]})
    for older in ((uid(2, "c"), T0 - 100), (uid(3, "c"), T0 - 500)):
        resp = share(signing, reset=older)
        assert resp.json()["reset"] == {"id": uid(1, "c"), "at": T0 - 100}
        assert totals(resp) == {"flapping": (1, 1)}


def test_a_cleared_baseline_is_never_added_again(phone_app, paired):
    signing, _, _ = paired
    share(signing, {"baseline": baseline(1, {"flapping": (10, 7)}, at=T0 - 300)})
    share(signing, reset=(uid(1, "c"), T0 - 100))
    again = share(signing, {"baseline": baseline(1, {"flapping": (10, 7)}, at=T0 - 10)})
    assert again.json()["ignored"] == 1 and totals(again) == {}


def test_a_time_after_the_servers_clock_is_clamped(phone_app, paired, fake_clock):
    signing, _, _ = paired
    share(signing, {"answers": [answer(1, at=T0 + 3600)]})         # a phone clock ahead
    fake_clock.advance(10)
    # stored at T0, so a reset at T0 + 5 clears it (at T0 + 3600 it would have stayed)
    assert totals(share(signing, reset=(uid(1, "c"), T0 + 5))) == {}
    # a reset ahead of the clock is clamped too
    resp = share(signing, reset=(uid(2, "c"), T0 + 99999))
    assert resp.json()["reset"] == {"id": uid(2, "c"), "at": T0 + 10}


def test_unknown_labels_are_kept_and_summed(phone_app, paired):
    signing, _, _ = paired
    share(signing, {"answers": [answer(1, "a_newer_change")]})
    resp = share(signing, {"baseline": baseline(1, {"a_newer_change": (2, 1)})})
    assert totals(resp) == {"a_newer_change": (3, 2)}


def test_the_fold_at_the_bound(phone_app, paired, isolated_config):
    signing, _, _ = paired
    practice = phone_app.state.progress.practice
    practice.max_answer_rows, practice.fold_rows = 10, 4
    answers = [answer(i, correct=i % 2 == 0, at=T0 - 200 + i) for i in range(11)]
    assert totals(share(signing, {"answers": answers})) == {"flapping": (11, 6)}
    with db(isolated_config) as conn:
        assert conn.execute("SELECT COUNT(*) FROM answer").fetchone()[0] == 7
        assert conn.execute("SELECT seen, correct FROM base").fetchall() == [(4, 2)]
        through = int(conn.execute(
            "SELECT value FROM meta WHERE key = 'base_through'").fetchone()[0])
    assert through == T0 - 200 + 3                                # the newest folded answer
    # a reset older than the newest folded answer leaves `base` (4.7's approximation)
    older = share(signing, reset=(uid(1, "c"), T0 - 200 + 2))
    assert totals(older) == {"flapping": (4 + 7, 2 + 4)}
    # one at or after it clears `base` as well
    newer = share(signing, reset=(uid(2, "c"), T0 - 200 + 5))
    assert totals(newer) == {"flapping": (5, 3)}
    with db(isolated_config) as conn:
        assert conn.execute("SELECT COUNT(*) FROM base").fetchone()[0] == 0


# --- per-item bounds (4.7): never a whole-request refusal ----------------------------------------

def test_the_49th_unknown_label_is_ignored_but_the_rest_counts(phone_app, paired):
    signing, _, _ = paired
    unknown = [answer(i, f"unknown_{i:02d}") for i in range(MAX_UNKNOWN_LABELS)]
    assert share(signing, {"answers": unknown}).json()["accepted"] == MAX_UNKNOWN_LABELS
    mixed = share(signing, {"answers": [answer(100, "one_too_many"), answer(101, "flapping"),
                                        answer(102, "unknown_00")]})
    assert mixed.json()["accepted"] == 2 and mixed.json()["ignored"] == 1
    assert "one_too_many" not in mixed.json()["totals"]
    assert totals(mixed)["unknown_00"] == (2, 2)
    # a baseline entry with a refused label is left out; the rest of it counts
    left_out = share(signing, {"baseline": baseline(1, {"flapping": (3, 2), "refused_one": (5, 5)})})
    assert left_out.json()["accepted"] == 1
    assert totals(left_out)["flapping"] == (1 + 3, 1 + 2) and "refused_one" not in totals(left_out)


def test_the_10001st_baseline_is_ignored_but_the_requests_answers_count(phone_app, paired,
                                                                       isolated_config):
    signing, _, _ = paired
    assert share(signing, {"baseline": baseline(0, {"linking": (1, 1)})}).json()["accepted"] == 1
    with db(isolated_config) as conn:
        conn.executemany("INSERT INTO baseline(id, at, stats, counted) VALUES (?, ?, '{}', 1)",
                         [(os.urandom(16), T0 - 900) for _ in range(9_999)])
    resp = share(signing, {"baseline": baseline(1, {"flapping": (5, 5)}),
                           "answers": [answer(1), answer(2)]})
    assert resp.status_code == 200
    assert resp.json()["accepted"] == 2 and resp.json()["ignored"] == 1
    assert totals(resp) == {"flapping": (2, 2), "linking": (1, 1)}


def test_totals_are_clamped_to_32_bits(phone_app, paired, isolated_config):
    signing, _, _ = paired
    share(signing, {"answers": [answer(1)]})
    with db(isolated_config) as conn:
        conn.execute("INSERT INTO base(change, seen, correct) VALUES ('flapping', ?, ?)",
                     (2_147_483_000, 2_147_483_000))
    resp = share(signing, {"baseline": baseline(1, {"flapping": (1_000_000, 1_000_000)})})
    assert resp.json()["totals"]["flapping"] == {"seen": 2_147_483_647, "correct": 2_147_483_647}


@pytest.mark.parametrize("payload", [
    {"answers": [answer(1, at=1577836799)]},                         # before 2020
    {"answers": [answer(1, change="Flapping")]},
    {"answers": [answer(1, change="x" * 41)]},
    {"answers": [{**answer(1), "id": "not-a-uuid"}]},
    {"answers": [{**answer(1), "correct": "yes"}]},
    {"answers": [answer(i) for i in range(101)]},
    {"baseline": baseline(1, {"flapping": (3, 4)})},                 # correct > seen
    {"baseline": baseline(1, {"flapping": (1_000_001, 0)})},
    {"baseline": baseline(1, {f"label_{i}": (1, 1) for i in range(65)})},
    {"answers": "not a list"},
])
def test_shape_errors_refuse_the_request(phone_app, paired, payload):
    signing, _, _ = paired
    resp = share(signing, payload)
    assert resp.status_code == 400 and resp.json()["code"] == "invalid_request"


# --- the phone's reset and signed bodies (4.3) ---------------------------------------------------

def test_a_phones_reset_is_read_only_from_the_signed_query(phone_app, paired, fake_clock):
    signing, device_id, key = paired
    share(signing, {"answers": [answer(1)]})
    in_body = share(signing, {"reset": {"id": uid(1, "c"), "at": T0}})
    assert in_body.status_code == 400 and in_body.json()["code"] == "invalid_request"
    body = b"{}"
    half = signing.post(f"/api/phone/progress/practice?reset_id={uid(1, 'c')}"
                        f"&body_sha256={sha(body)}", content=body)
    assert half.status_code == 400
    # reset_at changed after signing
    signed = practice_target(body, (uid(1, "c"), T0 - 500))
    header = sign_header(device_id, key, "POST", signed, int(fake_clock()), "c" * 32)
    sent = practice_target(body, (uid(1, "c"), T0))
    resp = lan(phone_app).post(sent, content=body, headers={"Authorization": header})
    assert resp.status_code == 401 and resp.json()["code"] == "credential_rejected"
    assert totals(share(signing)) == {"flapping": (1, 1)}


def test_bodies_changed_after_signing_or_without_a_hash_are_refused(phone_app, paired,
                                                                    phone_store, media):
    signing, _, _ = paired
    job_id = finished(phone_store, media)
    signed = json.dumps({"answers": [answer(1)]}).encode()
    sent = json.dumps({"answers": [answer(1, correct=False)]}).encode()
    for path in (practice_target(signed), "/api/phone/progress/practice"):
        resp = signing.post(path, content=sent, headers=JSON_HEADERS)
        assert resp.status_code == 401 and resp.json()["code"] == "credential_rejected"
        if "body_sha256" not in path:           # refused before the body is read (4.7)
            assert resp.headers["connection"] == "close"
    library_id = phone_app.state.phone.library_id
    signed = json.dumps({"library_id": library_id, "changes": [change(job_id)]}).encode()
    sent = json.dumps({"library_id": library_id,
                       "changes": [change(job_id, saved=False)]}).encode()
    for path in (f"/api/phone/progress/saved?body_sha256={sha(signed)}",
                 "/api/phone/progress/saved"):
        resp = signing.post(path, content=sent, headers=JSON_HEADERS)
        assert resp.status_code == 401 and resp.json()["code"] == "credential_rejected"
    assert totals(share(signing)) == {}
    assert exchange(signing, phone_app).json()["items"] == []


def test_the_phone_routes_are_signed_and_json_bodies(phone_app, paired):
    client = lan(phone_app)
    body = b"{}"
    for path in (practice_target(body), f"/api/phone/progress/saved?body_sha256={sha(body)}"):
        resp = client.post(path, content=body)
        assert resp.status_code == 401
        # PhoneAccessMiddleware: a CR-01 route is in JSON_ROUTES
        raw = asgi_call(phone_app, "POST", path.encode())
        assert raw["status"] == 411
        assert json.loads(raw["body"])["code"] == "length_required"


# --- the audit lines (6.12, 6.13) ----------------------------------------------------------------

@pytest.fixture
def uvicorn_logging():
    logging.config.dictConfig(uvicorn.config.LOGGING_CONFIG)
    yield
    for name in ("uvicorn", "uvicorn.error", "uvicorn.access"):
        logger = logging.getLogger(name)
        logger.handlers.clear()
        logger.propagate = True


def test_an_applied_reset_prints_its_audit_line(uvicorn_logging, phone_server, tmp_path, capfd):
    store = JobStore(tmp_path / "workspace", analyze_fn=fake_analyze, corpus=None)
    app, signing, device_id = phone_server(store, name="Lab phone")
    capfd.readouterr()
    share(signing, reset=(uid(1, "c"), T0 - 100))
    share(signing, reset=(uid(2, "c"), T0 - 200))                  # older: not applied
    assert browser_post(loopback(app), {"reset": {"id": uid(3, "c"), "at": T0 - 50}}) \
        .status_code == 200
    browser_post(loopback(app), {"reset": {"id": uid(3, "c"), "at": T0 - 50}})   # again
    err = capfd.readouterr().err
    lines = [line for line in err.splitlines() if line.startswith("Practice history reset")]
    assert lines == [f"Practice history reset by phone Lab phone ({short_id(device_id)})",
                     "Practice history reset by the browser"]
    for secret in (str(tmp_path), "192.0.2.", getpass.getuser()):
        assert secret not in "\n".join(lines)


# --- where the history lives (3.2) ---------------------------------------------------------------

def test_the_history_survives_a_restart_and_a_workspace_switch(phone_app, paired, fake_clock,
                                                               phone_settings, phone_store,
                                                               media, tmp_path):
    signing, device_id, key = paired
    job_id = finished(phone_store, media)
    share(signing, {"answers": [answer(1), answer(2, "linking")]})
    saved_here = exchange(signing, phone_app, [change(job_id)])
    assert len(saved_here.json()["items"]) == 1
    fake_clock.advance(5)
    other = JobStore(tmp_path / "another-workspace", analyze_fn=fake_analyze, corpus=None)
    try:
        restarted = create_app(store=other, phone=phone_settings, web_dist=tmp_path / "nb",
                               allowed_roots=[tmp_path])
        client = lan(restarted)
        client.auth = PT1Auth(device_id, key, fake_clock)
        assert totals(share(client)) == {"flapping": (1, 1), "linking": (1, 1)}
        # another workspace is another library, with its own Saved list
        assert restarted.state.phone.library_id != phone_app.state.phone.library_id
        refused = exchange(client, restarted, library_id=phone_app.state.phone.library_id)
        assert refused.status_code == 409 and refused.json()["code"] == "library_changed"
        assert refused.json()["library_id"] == restarted.state.phone.library_id
        fresh = exchange(client, restarted)
        assert fresh.json()["items"] == [] and fresh.json()["full"] is True
    finally:
        other.shutdown()


def test_the_file_is_created_at_the_first_write_and_is_private(phone_app, paired,
                                                               isolated_config):
    signing, _, _ = paired
    assert share(signing).status_code == 200
    assert loopback(phone_app).get(BROWSER).status_code == 200
    assert not progress_file(isolated_config).exists()          # reads create nothing
    share(signing, {"answers": [answer(1)]})
    path = progress_file(isolated_config)
    assert path.is_file()
    if sys.platform == "win32":
        from phonotrainer.phone import winsec

        assert winsec.foreign_grantees(path) == set()
    else:
        assert stat.S_IMODE(os.stat(path).st_mode) == 0o600
    with db(isolated_config) as conn:
        assert conn.execute("PRAGMA journal_mode").fetchone()[0] == "delete"
        assert conn.execute("SELECT value FROM meta WHERE key = 'schema'").fetchone()[0] == "1"
    assert not list(isolated_config.glob("*.tmp"))


def test_an_app_without_settings_has_no_route_and_touches_nothing(phone_store, tmp_path,
                                                                  isolated_config):
    app = create_app(store=phone_store, web_dist=tmp_path / "nb", allowed_roots=[tmp_path])
    with TestClient(app):
        client = loopback(app)
        assert client.get(BROWSER).status_code == 404
        assert browser_post(client, {"answers": [answer(1)]}).status_code == 405
    assert not isolated_config.exists()
    assert not (phone_store.root / "saved.json").exists()


# --- fail closed (3.2) ---------------------------------------------------------------------------

def _bad_history(path: Path, kind: str) -> None:
    ConfigDir(path.parent).ensure()
    if kind == "random bytes":
        path.write_bytes(os.urandom(4096))
        return
    conn = sqlite3.connect(path)
    with conn:
        if kind == "no tables":
            conn.execute("CREATE TABLE something_else(x)")
        else:
            conn.executescript(progress_mod._SCHEMA_SQL.replace("'1'", "'2'"))
    conn.close()


@pytest.mark.parametrize("kind", ["random bytes", "no tables", "schema 2"])
def test_an_unreadable_history_is_left_untouched(kind, phone_store, phone_settings, tmp_path,
                                                 isolated_config, caplog, fake_clock):
    path = progress_file(isolated_config)
    _bad_history(path, kind)
    before = path.read_bytes()
    enable_phone_access(phone_settings)
    app = create_app(store=phone_store, phone=phone_settings, web_dist=tmp_path / "nb",
                     allowed_roots=[tmp_path])
    with TestClient(app), caplog.at_level(logging.WARNING, logger="phonotrainer.phone"):
        signing, _ = paired_client(app, fake_clock)
        for resp in (share(signing), share(signing, {"answers": [answer(1)]}),
                     share(signing, reset=(uid(1, "c"), T0)),
                     loopback(app).get(BROWSER),
                     browser_post(loopback(app), {"answers": [answer(2)]})):
            assert resp.status_code == 503, resp.text
            assert resp.json()["code"] == "store_unavailable"
        warnings = [r.getMessage() for r in caplog.records
                    if "progress.sqlite3" in r.getMessage()]
        assert warnings == [progress_mod.PRACTICE_WARNING]
        assert path.read_bytes() == before
        # moved away by the operator: a new, empty history starts at the next write
        path.rename(path.with_name("progress.old"))
        assert totals(share(signing, {"answers": [answer(3)]})) == {"flapping": (1, 1)}


@pytest.mark.parametrize("content", [
    "not json {",
    json.dumps([]),
    json.dumps({"list_id": "1" * 32, "version": 1, "pruned_through": 0, "entries": []}),
    json.dumps({"format": 2, "list_id": "1" * 32, "version": 0, "pruned_through": 0,
                "entries": {}}),
    json.dumps({"list_id": "1" * 32, "version": 1, "pruned_through": 0,
                "entries": {"wrong key": {"kind": "word"}}}),
])
def test_an_unreadable_saved_list_is_left_untouched(content, phone_store, phone_settings,
                                                    media, tmp_path, caplog, fake_clock):
    job_id = finished(phone_store, media)
    path = phone_store.root / "saved.json"
    path.write_text(content, encoding="utf-8")
    before = path.read_bytes()
    enable_phone_access(phone_settings)
    app = create_app(store=phone_store, phone=phone_settings, web_dist=tmp_path / "nb",
                     allowed_roots=[tmp_path])
    with caplog.at_level(logging.WARNING, logger="phonotrainer.phone"):
        with TestClient(app):                              # the start-up sweep runs
            signing, _ = paired_client(app, fake_clock)
            for changes in ([], [change(job_id)]):
                resp = exchange(signing, app, changes)
                assert resp.status_code == 503 and resp.json()["code"] == "store_unavailable"
            # the job-deletion listener leaves it alone too
            assert loopback(app).delete(f"/api/jobs/{job_id}").status_code == 204
    warnings = [r.getMessage() for r in caplog.records if "saved.json" in r.getMessage()]
    assert warnings == [progress_mod.SAVED_WARNING]
    assert path.read_bytes() == before


# --- the Saved list (6.12 rule 5) ----------------------------------------------------------------

@pytest.fixture
def saved_setup(phone_app, paired, phone_store, media, fake_clock):
    """(app, phone A, phone B, a finished job id)."""
    signing, _, _ = paired
    other, _ = paired_client(phone_app, fake_clock, name="Pixel 7")
    return phone_app, signing, other, finished(phone_store, media)


def items(resp) -> list[dict]:
    assert resp.status_code == 200, resp.text
    return resp.json()["items"]


def test_last_change_wins_and_a_tie_keeps_the_unsave(saved_setup):
    app, a, b, job = saved_setup
    first = exchange(a, app, [change(job, at=T0 - 100)])
    assert first.json()["full"] is True and items(first) == [change(job, at=T0 - 100)]
    assert set(first.json()) == {"library_id", "cursor", "full", "items", "dropped",
                                 "not_shared"}
    tie = exchange(b, app, [change(job, saved=False, at=T0 - 100)], cursor=first.json()["cursor"])
    assert items(tie) == [change(job, saved=False, at=T0 - 100)]       # the unsave wins a tie
    # a save at the same time loses, and its sender is told the item's state
    lost = exchange(a, app, [change(job, at=T0 - 100)], cursor=first.json()["cursor"])
    assert items(lost) == [change(job, saved=False, at=T0 - 100)]
    # an unsave tying a stored unsave applies too (rule 5: "equal and it is an unsave")
    other_unsave = change(job, saved=False, at=T0 - 100, label=None)
    tied = exchange(b, app, [other_unsave], cursor=lost.json()["cursor"])
    assert items(tied) == [other_unsave]
    assert tied.json()["cursor"] != lost.json()["cursor"]
    later = exchange(a, app, [change(job, at=T0 - 50)], cursor=tied.json()["cursor"])
    assert items(later) == [change(job, at=T0 - 50)]


def test_a_tombstone_defeats_an_older_save_from_a_device_that_was_apart(saved_setup):
    """F-09-AC5: unsaved on B, then A (apart since before) sends an older save."""
    app, a, b, job = saved_setup
    exchange(a, app, [change(job, at=T0 - 300)])
    exchange(b, app, [change(job, saved=False, at=T0 - 100)])
    apart = exchange(a, app, [change(job, at=T0 - 200)])
    assert items(apart) == []                       # a full list: the item is not saved
    assert apart.json()["dropped"] == [] and apart.json()["not_shared"] == []
    later = exchange(a, app, [change(job, at=T0 - 10)])
    assert items(later) == [change(job, at=T0 - 10)]


def test_cursors(saved_setup, phone_store):
    app, a, b, job = saved_setup
    none_yet = exchange(a, app)
    assert none_yet.json()["full"] is True and items(none_yet) == []
    cursor = exchange(a, app, [change(job, word=0)]).json()["cursor"]
    same = exchange(a, app, cursor=cursor)
    assert same.json()["full"] is False and items(same) == []
    exchange(b, app, [change(job, word=1), change(job, word=2, saved=False)])
    since = exchange(a, app, cursor=cursor)
    assert since.json()["full"] is False
    assert [(i["word"], i["saved"]) for i in items(since)] == [(1, True), (2, False)]
    list_id, version = since.json()["cursor"].split(":")
    for stale in (f"{list_id}:{int(version) + 5}", "x", f"{'f' * 32}:1", None):
        resp = exchange(a, app, cursor=stale)
        assert resp.json()["full"] is True
        assert [(i["word"], i["saved"]) for i in items(resp)] == [(0, True), (1, True)]
    # the file deleted and recreated: a new list id, so an old cursor gets a full list
    (phone_store.root / "saved.json").unlink()
    fresh = exchange(b, app, [change(job, word=3)])
    assert fresh.json()["cursor"].split(":")[0] != list_id
    resp = exchange(a, app, cursor=since.json()["cursor"])
    assert resp.json()["full"] is True and [i["word"] for i in items(resp)] == [3]


def test_tombstones_are_pruned_after_180_days(saved_setup, fake_clock, phone_store):
    app, a, b, job = saved_setup
    before = exchange(a, app, [change(job, word=0)]).json()["cursor"]
    after = exchange(b, app, [change(job, word=1, saved=False)]).json()["cursor"]
    fake_clock.advance(181 * 86400)
    old = exchange(a, app, cursor=before)
    assert old.json()["full"] is True                     # it may have missed the tombstone
    data = json.loads((phone_store.root / "saved.json").read_text(encoding="utf-8"))
    assert list(data["entries"]) == [f"word:{job}:0:0"]
    assert data["pruned_through"] == int(after.split(":")[1])
    assert exchange(b, app, cursor=after).json()["full"] is False


def test_changes_outside_a_finished_job_are_dropped(saved_setup):
    app, a, _, job = saved_setup
    outside = [change("20000101-000000-0000"),                     # no such job
               change(job, segment=2),                             # summary.segments is 2
               change(job, segment=1, first=2, kind="short", word=None),   # first after segment
               change(job, word=5),                                # summary.words is 5
               change(job, segment=0, first=2)]
    resp = exchange(a, app, outside + [change(job, segment=1, word=4)])
    assert resp.json()["dropped"] == outside
    assert [(i["segment"], i["word"]) for i in items(resp)] == [(1, 4)]
    over = exchange(a, app, [change(job, segment=1_000_001)])
    assert over.status_code == 400 and over.json()["code"] == "invalid_request"


def test_a_change_for_an_unfinished_job_is_dropped(phone_server, tmp_path):
    import threading

    release = threading.Event()

    def analyze(media_path, out_dir, progress=lambda m: None, **options):
        release.wait(timeout=30)
        return fake_analyze(media_path, out_dir, progress=progress, **options)

    store = JobStore(tmp_path / "workspace", analyze_fn=analyze, corpus=None)
    media = tmp_path / "slow.wav"
    media.write_bytes(b"RIFF fake media")
    running = store.create(media)
    wait_until(lambda: store.get(running.id).status == "running")
    app, signing, _ = phone_server(store)
    try:
        resp = exchange(signing, app, [change(running.id)])
        assert resp.json()["dropped"] == [change(running.id)] and items(resp) == []
    finally:
        release.set()


def test_a_deleted_jobs_entries_go_and_never_come_back(saved_setup, phone_store, media):
    app, a, _, job = saved_setup
    kept = finished(phone_store, media)
    assert kept != job
    cursor = exchange(a, app, [change(job), change(kept)]).json()["cursor"]
    assert loopback(app).delete(f"/api/jobs/{job}").status_code == 204    # the browser
    data = json.loads((phone_store.root / "saved.json").read_text(encoding="utf-8"))
    assert [e["job_id"] for e in data["entries"].values()] == [kept]
    again = exchange(a, app, [change(job, at=T0 - 10)], cursor=cursor)
    assert again.json()["dropped"] == [change(job, at=T0 - 10)]
    assert [i["job_id"] for i in items(exchange(a, app))] == [kept]


def test_the_start_up_sweep_drops_jobs_that_disappeared(phone_store, phone_settings, media,
                                                        tmp_path, fake_clock):
    job = finished(phone_store, media)
    seeded = {}
    for job_id in (job, "20000101-000000-0000"):
        entry = {**change(job_id), "version": len(seeded) + 1}
        seeded[entry_key(entry)] = entry
    seed(phone_store, seeded)
    enable_phone_access(phone_settings)
    app = create_app(store=phone_store, phone=phone_settings, web_dist=tmp_path / "nb",
                     allowed_roots=[tmp_path])
    with TestClient(app):
        signing, _ = paired_client(app, fake_clock)
        assert [i["job_id"] for i in items(exchange(signing, app))] == [job]


def test_another_library_is_refused(saved_setup):
    app, a, _, job = saved_setup
    resp = exchange(a, app, [change(job)], library_id="lib_" + "z" * 26)
    assert resp.status_code == 409
    assert resp.json() == {"detail": "This computer is using another library now.",
                           "code": "library_changed", "library_id": app.state.phone.library_id}


def seed(store, entries: dict, *, list_id: str = "1" * 32, version: int | None = None,
         pruned: int = 0) -> None:
    """Write a saved.json as the server would (a new file, so it is read again)."""
    data = {"format": 1, "list_id": list_id,
            "version": version if version is not None
            else max([e["version"] for e in entries.values()] or [0]),
            "pruned_through": pruned, "entries": entries}
    fd, tmp = tempfile.mkstemp(dir=store.root, suffix=".tmp")
    with os.fdopen(fd, "w", encoding="utf-8") as fh:
        json.dump(data, fh)
    os.replace(tmp, store.root / "saved.json")


def big_job(store, job_id: str) -> None:
    """Let a job hold every position (the seeded lists need many keys)."""
    store.get(job_id).summary = {"segments": 1_000_001, "words": 1_000_001}


def many(job_id: str, count: int, *, saved: bool = True, start: int = 0,
         first_version: int = 1, at: int = T0 - 1000) -> dict:
    entries = {}
    for index in range(count):
        entry = {**change(job_id, segment=start + index, saved=saved, at=at + index),
                 "version": first_version + index}
        entries[entry_key(entry)] = entry
    return entries


def test_a_save_beyond_5000_is_not_shared_while_unsaves_apply(saved_setup, phone_store):
    app, a, _, job = saved_setup
    big_job(phone_store, job)
    seed(phone_store, many(job, 5_000))
    new_save = change(job, segment=10_000)
    unsave = change(job, segment=0, saved=False, at=T0 - 10)
    after_unsave = change(job, segment=10_001)
    resp = exchange(a, app, [new_save, unsave, after_unsave], cursor="1" * 32 + ":5000")
    assert resp.json()["not_shared"] == [new_save]
    assert [(i["segment"], i["saved"]) for i in items(resp)] == [(0, False), (10_001, True)]


def test_more_than_5000_changes_after_a_cursor_give_the_full_list(saved_setup, phone_store):
    app, a, _, job = saved_setup
    big_job(phone_store, job)
    entries = many(job, 4_000) | many(job, 1_001, saved=False, start=4_000, first_version=4_001)
    seed(phone_store, entries)
    resp = exchange(a, app, cursor="1" * 32 + ":0")
    assert resp.json()["full"] is True and len(items(resp)) == 4_000
    resp = exchange(a, app, cursor="1" * 32 + ":1")
    assert resp.json()["full"] is False and len(items(resp)) == 5_000


def test_an_unsave_beyond_10000_entries_prunes_the_oldest_tombstone(saved_setup, phone_store):
    app, a, _, job = saved_setup
    big_job(phone_store, job)
    entries = many(job, 5_000) | many(job, 5_000, saved=False, start=5_000,
                                      first_version=5_001, at=T0 - 900_000)
    seed(phone_store, entries)
    oldest = entry_key(change(job, segment=5_000))
    resp = exchange(a, app, [change(job, segment=20_000, saved=False, at=T0 - 5)],
                    cursor="1" * 32 + ":10000")
    assert [(i["segment"], i["saved"]) for i in items(resp)] == [(20_000, False)]
    data = json.loads((phone_store.root / "saved.json").read_text(encoding="utf-8"))
    assert len(data["entries"]) == 10_000 and oldest not in data["entries"]
    assert data["pruned_through"] == 5_001
    assert exchange(a, app, cursor="1" * 32 + ":5000").json()["full"] is True
    assert exchange(a, app, cursor="1" * 32 + ":5001").json()["full"] is False


def at_bound(job_id: str, saved: bool = True) -> dict:
    return {"kind": "short", "job_id": job_id, "segment": 1_000_000, "word": 1_000_000,
            "short_first_segment": 1_000_000, "change": "c" * 40, "saved": saved, "at": T0}


def test_the_worst_case_saved_answer_is_under_1_mib(saved_setup, phone_store):
    app, a, _, job = saved_setup
    entries = {}
    for index in range(5_000):
        entry = {**at_bound(f"20261010-{index:06d}-4be1"), "version": index + 1}
        entries[entry_key(entry)] = entry
    seed(phone_store, entries)
    dropped = [at_bound(f"20000101-{index:06d}-ffff", saved=False) for index in range(80)]
    payload = {"library_id": app.state.phone.library_id, "cursor": None, "changes": dropped}
    assert len(compact(payload)) <= 16 * 1024
    resp = exchange(a, app, dropped)
    assert resp.json()["full"] is True and len(items(resp)) == 5_000
    assert len(resp.json()["dropped"]) == 80
    assert len(resp.content) < MIB


def test_the_worst_case_bodies_fit_in_16_kib(phone_app, paired):
    signing, _, _ = paired
    labels = [f"{chr(97 + i // 26)}{chr(97 + i % 26)}" + "x" * 38 for i in range(64)]
    worst_baseline = {"baseline": {"id": uid(1, "b"), "at": T0,
                                   "stats": {label: {"seen": 1_000_000, "correct": 1_000_000}
                                             for label in labels}}}
    worst_answers = {"answers": [{"id": uid(i), "change": labels[0], "correct": False,
                                  "at": T0} for i in range(100)]}
    for payload in (worst_baseline, worst_answers):
        assert len(compact(payload)) <= 16 * 1024
        assert share(signing, payload).status_code == 200
    too_big = compact({"answers": [], "pad": "x" * (16 * 1024)})
    resp = signing.post(practice_target(too_big), content=too_big, headers=JSON_HEADERS)
    assert resp.status_code == 413 and resp.json()["code"] == "too_large"


# --- the browser's routes (6.13) -----------------------------------------------------------------

@pytest.fixture
def browser_app(phone_store, tmp_path, isolated_config):
    """An app as `phonotrainer ui` builds it with phone access off."""
    app = create_app(store=phone_store, web_dist=tmp_path / "nb", allowed_roots=[tmp_path],
                     shared_progress=SharedProgressSettings(config_dir=isolated_config))
    with TestClient(app):
        yield app


def test_the_browser_shares_its_history(browser_app, isolated_config):
    client = loopback(browser_app)
    empty = client.get(BROWSER)
    assert empty.status_code == 200
    assert empty.json() == {"shared_progress": 1, "server_time": empty.json()["server_time"],
                            "reset": None, "totals": {}, "accepted": 0, "ignored": 0}
    assert empty.headers["cache-control"] == "no-store"
    assert not progress_file(isolated_config).exists()
    now = empty.json()["server_time"]
    first = browser_post(client, {"baseline": baseline(1, {"flapping": (10, 7)}, at=now)})
    assert first.json()["accepted"] == 1
    resp = browser_post(client, {"answers": [answer(1, at=now)]})
    assert resp.json()["totals"] == {"flapping": {"seen": 11, "correct": 8}}
    reset = browser_post(client, {"reset": {"id": uid(1, "c"), "at": now}})
    assert reset.json()["reset"] == {"id": uid(1, "c"), "at": now} and reset.json()["totals"] == {}
    bad = browser_post(client, {"answers": [answer(1, at=10)]})
    assert bad.status_code == 400
    assert bad.json() == {"detail": "The request is malformed.", "code": "invalid_request"}


def test_the_browser_routes_exist_in_every_mode_served(uvicorn_calls, monkeypatch, tmp_path,
                                                       isolated_config, fake_netinfo):
    from phonotrainer import server
    from phonotrainer.phone import connections

    monkeypatch.setattr(connections, "raise_open_file_limit", lambda: None)
    monkeypatch.chdir(tmp_path)
    real_create_app = server.create_app
    stores = []

    def create_app_on_a_test_store(workspace, **kwargs):
        """serve()'s own arguments, on a store without the corpus database."""
        stores.append(JobStore(tmp_path / "ws", analyze_fn=fake_analyze, corpus=None))
        kwargs.pop("allowed_roots", None)
        return real_create_app(store=stores[-1], web_dist=tmp_path / "nb",
                               allowed_roots=[tmp_path], **kwargs)

    monkeypatch.setattr(server, "create_app", create_app_on_a_test_store)
    settings = PhoneSettings(config_dir=isolated_config, netinfo=fake_netinfo,
                             discovery_port=0, discovery_host="127.0.0.1")
    enable_phone_access(settings)
    for phone in (None, settings, "suspended"):
        if phone == "suspended":
            fake_netinfo.at_cafe()
            phone = settings
        uvicorn_calls.clear()
        server.serve(workspace=tmp_path / "ws", open_browser=False, phone=phone)
        (app, _), = uvicorn_calls
        try:
            resp = loopback(app).get(BROWSER)
            assert resp.status_code == 200 and resp.json()["shared_progress"] == 1
            assert app.state.progress.config.path == isolated_config
        finally:
            stores[-1].shutdown()
    assert not progress_file(isolated_config).exists()
    assert sorted(os.listdir(tmp_path)) == ["ws"]          # no corpus, no data/ anywhere


def test_the_browser_routes_are_loopback_only(browser_app, phone_app):
    # phone access off, but the server bound to a network address by hand (--host)
    for app in (browser_app, phone_app):
        resp = lan(app).get(BROWSER)
        assert resp.status_code == 403 and resp.json()["code"] == "lan_forbidden"
        resp = browser_post(lan(app), {"answers": [answer(1)]})
        assert resp.status_code == 403 and resp.json()["code"] == "lan_forbidden"


@pytest.mark.parametrize("origin, allowed", [
    ("http://127.0.0.1:8000", True), ("http://localhost:5173", True), ("http://[::1]:8000", True),
    ("https://evil.example", False), ("null", False), ("http://127.0.0.1.evil.example", False),
])
def test_the_origin_rule(browser_app, origin, allowed):
    client = loopback(browser_app)
    for resp in (client.get(BROWSER, headers={"Origin": origin}),
                 browser_post(client, {}, Origin=origin)):
        if allowed:
            assert resp.status_code == 200, resp.text
        else:
            assert resp.status_code == 403
            assert resp.json()["code"] == "cross_origin"


def test_sec_fetch_site_and_the_host_rule(browser_app):
    client = loopback(browser_app)
    cross = browser_post(client, {"answers": [answer(1)]}, **{"Sec-Fetch-Site": "cross-site"})
    assert cross.status_code == 403 and cross.json() == {"detail": "cross-origin request"}
    assert browser_post(client, {}, **{"Sec-Fetch-Site": "same-origin"}).status_code == 200
    rebound = client.get(BROWSER, headers={"Host": "attacker.example"})
    assert rebound.status_code == 400 and rebound.json()["code"] == "bad_host"


LOOPBACK = {"client": ("127.0.0.1", 50000), "server": ("127.0.0.1", 8000)}


@pytest.mark.parametrize("mode", ["off", "on"])
def test_the_browser_body_rules(mode, browser_app, phone_app):
    app = browser_app if mode == "off" else phone_app
    client = loopback(app)

    def chunks():
        yield b"{}"

    chunked = client.post(BROWSER, content=chunks(), headers=JSON_HEADERS)
    assert chunked.status_code == 411 and chunked.json()["code"] == "length_required"
    no_length = asgi_call(app, "POST", BROWSER.encode(), **LOOPBACK,
                          headers=[(b"content-type", b"application/json")])
    assert no_length["status"] == 411
    declared = asgi_call(app, "POST", BROWSER.encode(), **LOOPBACK,
                         headers=[(b"content-type", b"application/json"),
                                  (b"content-length", str(16 * 1024 + 1).encode())])
    assert declared["status"] == 413 and json.loads(declared["body"])["code"] == "too_large"
    assert declared["headers"]["connection"] == "close"
    text = client.post(BROWSER, content=b"{}", headers={"Content-Type": "text/plain"})
    assert text.status_code == 415 and text.json()["code"] == "unsupported_type"


def test_a_body_nested_deeper_than_the_parser_is_malformed(browser_app, phone_app, paired):
    deep = b"[" * 16000                       # under 16 KiB, deeper than json.loads goes
    resp = loopback(browser_app).post(BROWSER, content=deep, headers=JSON_HEADERS)
    assert resp.status_code == 400, resp.text
    assert resp.json()["code"] == "invalid_request"
    signing, _, _ = paired
    for path in (practice_target(deep), f"/api/phone/progress/saved?body_sha256={sha(deep)}"):
        resp = signing.post(path, content=deep, headers=JSON_HEADERS)
        assert resp.status_code == 400, (path, resp.text)
        assert resp.json()["code"] == "invalid_request"
    assert totals(share(signing)) == {}


def test_a_body_longer_than_declared_is_never_read_past_the_limit(browser_app):
    """The stream holds more than its Content-Length says: reading stops at the
    chunk that crosses 16 KiB + 1 bytes."""
    chunk = b"x" * 1024
    received = []

    async def run():
        scope = {"type": "http", "asgi": {"version": "3.0"}, "http_version": "1.1",
                 "scheme": "http", "method": "POST", "path": BROWSER,
                 "raw_path": BROWSER.encode(), "query_string": b"", "root_path": "",
                 "client": ("127.0.0.1", 50000), "server": ("127.0.0.1", 8000),
                 "headers": [(b"host", b"127.0.0.1:8000"), (b"content-length", b"100"),
                             (b"content-type", b"application/json")], "state": {}}
        sent = []

        async def receive():
            received.append(len(chunk))
            if len(received) > 1000:
                return {"type": "http.disconnect"}
            return {"type": "http.request", "body": chunk, "more_body": True}

        async def send(message):
            sent.append(message)

        await browser_app(scope, receive, send)
        return sent

    sent = asyncio.run(run())
    start = next(m for m in sent if m["type"] == "http.response.start")
    assert start["status"] == 413
    assert sum(received) <= 16 * 1024 + 1 + len(chunk)
