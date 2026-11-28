"""Deleting a finished analysis from a phone (server-contract 6.11; S-25, S-05, S-06).

`POST /api/phone/jobs/{id}/delete-finished?server_id=…&library_id=…&body_sha256=…`
deletes one `done` job of the current library, whoever created it, through the
same `JobStore.delete` the browser's "Delete" uses. The target (job id, server
id, library id) and the body's SHA-256 are in the signed request target, so a
recorded deletion can be neither re-targeted nor given another body.
"""

import getpass
import hashlib
import json
import logging.config
import threading
from pathlib import Path

import pytest
import uvicorn
from click.testing import CliRunner
from conftest import fake_analyze, lan, loopback, mk_analysis, paired_client, wait_until
from phone_fixtures import PT1Auth, sign_header
from test_phone_events import receive_until

from phonotrainer.cli import main
from phonotrainer.db import Corpus
from phonotrainer.jobs import JobStore
from phonotrainer.phone import audit as audit_mod
from phonotrainer.phone.audit import short_id
from phonotrainer.phone.config import ConfigDir
from phonotrainer.phone.identity import ServerIdentity
from phonotrainer.server import create_app

KEY = "00000000-0000-4000-8000-000000000005"
KEY2 = "00000000-0000-4000-8000-000000000006"
UNKNOWN_JOB = "20000101-000000-0000"


def body_of(key: str = KEY) -> bytes:
    return json.dumps({"client_request_id": key}).encode()


def target(app, job_id: str, body: bytes, *, server_id=None, library_id=None,
           body_sha256=None) -> str:
    phone = app.state.phone
    server_id = phone.identity.server_id if server_id is None else server_id
    library_id = phone.library_id if library_id is None else library_id
    digest = hashlib.sha256(body).hexdigest() if body_sha256 is None else body_sha256
    query = f"server_id={server_id}&library_id={library_id}"
    if digest:
        query += f"&body_sha256={digest}"
    return f"/api/phone/jobs/{job_id}/delete-finished?{query}"


def delete_finished(client, app, job_id: str, key: str = KEY, **kwargs):
    body = body_of(key)
    return client.post(target(app, job_id, body, **kwargs), content=body,
                       headers={"Content-Type": "application/json"})


@pytest.fixture
def media(tmp_path):
    path = tmp_path / "Secret title clip.wav"
    path.write_bytes(b"RIFF fake media")
    return path


def done(store, job_id: str) -> None:
    wait_until(lambda: store.get(job_id).status == "done")


def finished_job(store, media) -> str:
    """A job the browser or the command line made (no device)."""
    job = store.create(media)
    done(store, job.id)
    return job.id


def gone(client, job_id: str) -> bool:
    return client.get(f"/api/phone/jobs/{job_id}").json().get("code") == "unknown_job"


# --- what it deletes -----------------------------------------------------------------------

def test_a_finished_job_of_the_browser_is_deleted(phone_app, paired, phone_store, media):
    signing, _, _ = paired
    created = loopback(phone_app).post("/api/jobs", json={"path": str(media)})
    job_id = created.json()["id"]
    done(phone_store, job_id)
    job_dir = phone_store.get(job_id).dir
    resp = delete_finished(signing, phone_app, job_id)
    assert resp.status_code == 200, resp.text
    assert resp.json() == {"job_id": job_id, "already_gone": False, "imported": False}
    assert resp.headers["cache-control"] == "no-store"
    assert gone(signing, job_id)
    assert job_id not in [j["id"] for j in loopback(phone_app).get("/api/jobs").json()]
    wait_until(lambda: not job_dir.exists())


def test_a_finished_job_of_the_command_line_and_of_another_phone_are_deleted(
        phone_app, paired, phone_store, media, fake_clock):
    signing, _, _ = paired
    cli_job = finished_job(phone_store, media)
    other, _ = paired_client(phone_app, fake_clock, name="Pixel 7")
    made = other.post("/api/phone/jobs/link", json={"client_request_id": KEY2,
                                                    "url": "https://youtu.be/abc123def45"})
    assert made.status_code == 201, made.text
    other_job = made.json()["job"]["id"]
    done(phone_store, other_job)
    assert signing.get(f"/api/phone/jobs/{other_job}").json()["own"] is False
    for job_id in (cli_job, other_job):
        resp = delete_finished(signing, phone_app, job_id)
        assert resp.json() == {"job_id": job_id, "already_gone": False, "imported": False}
        assert gone(signing, job_id)


def test_an_imported_job_only_leaves_the_list(phone_server, tmp_path):
    corpus = Corpus(tmp_path / "corpus.sqlite3")
    store = JobStore(tmp_path / "workspace", analyze_fn=fake_analyze, corpus=corpus)
    app, signing, _ = phone_server(store)
    result_dir = tmp_path / "elsewhere" / "out"
    result_dir.mkdir(parents=True)
    (result_dir / "analysis.json").write_text(json.dumps(mk_analysis()), encoding="utf-8")
    job = store.import_dir(result_dir)
    assert [row["job_id"] for row in corpus.analyses()] == [job.id]
    resp = delete_finished(signing, app, job.id)
    assert resp.status_code == 200, resp.text
    assert resp.json() == {"job_id": job.id, "already_gone": False, "imported": True}
    assert gone(signing, job.id)
    # its result folder outside the workspace stays, and so do its corpus rows
    assert (result_dir / "analysis.json").is_file()
    assert [row["job_id"] for row in corpus.analyses()] == [None]


def test_both_channels_send_deleted(phone_app, paired, phone_store, media, fake_clock):
    signing, device_id, key = paired
    job_id = finished_job(phone_store, media)
    phone_channel = lan(phone_app)
    upgrade = sign_header(device_id, key, "GET", "/api/phone/events", int(fake_clock()),
                          "9" * 32)
    with loopback(phone_app).websocket_connect("ws://127.0.0.1:8000/ws/jobs") as browser, \
            phone_channel.websocket_connect("ws://192.0.2.10:8000/api/phone/events",
                                            headers={"Authorization": upgrade}) as phone:
        assert receive_until(browser, lambda f: f["type"] == "snapshot")
        assert receive_until(phone, lambda f: f["type"] == "snapshot")
        assert delete_finished(signing, phone_app, job_id).status_code == 200
        deleted = {"type": "deleted", "id": job_id}
        assert receive_until(browser, lambda f: f["type"] == "deleted")[-1] == deleted
        assert receive_until(phone, lambda f: f["type"] == "deleted")[-1] == deleted


def test_the_jobs_saved_entries_are_dropped(phone_app, paired, phone_store, media):
    """The Saved list loses the job's entries (6.12 rule 5), and they are never
    accepted again (spec F-09-AC6)."""
    from test_progress import change, exchange

    signing, _, _ = paired
    job_id = finished_job(phone_store, media)
    kept = finished_job(phone_store, media)
    saved = exchange(signing, phone_app, [change(job_id), change(kept)])
    assert len(saved.json()["items"]) == 2
    assert delete_finished(signing, phone_app, job_id).status_code == 200
    assert [i["job_id"] for i in exchange(signing, phone_app).json()["items"]] == [kept]
    again = exchange(signing, phone_app, [change(job_id, word=1)])
    assert again.json()["dropped"] == [change(job_id, word=1)]


# --- already gone ----------------------------------------------------------------------------

def test_already_gone_is_a_success(phone_app, paired, phone_store, media):
    signing, _, _ = paired
    resp = delete_finished(signing, phone_app, UNKNOWN_JOB)
    assert resp.status_code == 200
    assert resp.json() == {"job_id": UNKNOWN_JOB, "already_gone": True, "imported": None}
    # a second call with the same key (the answer to the first was lost, QT-16)
    job_id = finished_job(phone_store, media)
    assert delete_finished(signing, phone_app, job_id).json()["already_gone"] is False
    again = delete_finished(signing, phone_app, job_id)
    assert again.status_code == 200
    assert again.json() == {"job_id": job_id, "already_gone": True, "imported": None}


def test_a_deletion_racing_the_browsers_is_already_gone(phone_app, paired, phone_store, media,
                                                        monkeypatch):
    """The browser deletes the job between the status check and `JobStore.delete`."""
    signing, _, _ = paired
    job_id = finished_job(phone_store, media)
    original_get = phone_store.get
    race = [True]

    def get(wanted):
        job = original_get(wanted)
        if wanted == job_id and race:
            race.clear()
            phone_store.delete(wanted)            # the browser's "Delete", right now
        return job

    monkeypatch.setattr(phone_store, "get", get)
    resp = delete_finished(signing, phone_app, job_id)
    assert resp.status_code == 200, resp.text
    assert resp.json() == {"job_id": job_id, "already_gone": True, "imported": None}


# --- what it refuses -------------------------------------------------------------------------

def test_the_binding_server_id_then_library_id(phone_app, paired, phone_store, media):
    signing, _, _ = paired
    job_id = finished_job(phone_store, media)
    resp = delete_finished(signing, phone_app, job_id, server_id="srv_" + "a" * 26)
    assert resp.status_code == 409
    assert resp.json()["code"] == "different_computer"
    resp = delete_finished(signing, phone_app, job_id, library_id="lib_" + "b" * 26)
    assert resp.status_code == 409
    assert resp.json() == {"detail": "This computer is using another library now.",
                           "code": "library_changed",
                           "library_id": phone_app.state.phone.library_id}
    # both wrong: the server id is checked first
    resp = delete_finished(signing, phone_app, job_id, server_id="srv_" + "a" * 26,
                           library_id="lib_" + "b" * 26)
    assert resp.json()["code"] == "different_computer"
    assert phone_store.get(job_id).status == "done"           # nothing was deleted


@pytest.mark.parametrize("field, value", [
    ("server_id", "nope"), ("library_id", "nope"), ("server_id", ""), ("library_id", ""),
])
def test_malformed_ids_are_invalid_requests(phone_app, paired, phone_store, media, field, value):
    signing, _, _ = paired
    job_id = finished_job(phone_store, media)
    resp = delete_finished(signing, phone_app, job_id, **{field: value})
    assert resp.status_code == 400 and resp.json()["code"] == "invalid_request"


def test_a_malformed_job_id_or_key_is_an_invalid_request(phone_app, paired):
    signing, _, _ = paired
    resp = delete_finished(signing, phone_app, "not-a-job")
    assert resp.status_code == 400 and resp.json()["code"] == "invalid_request"
    resp = delete_finished(signing, phone_app, UNKNOWN_JOB, key="not-a-uuid")
    assert resp.status_code == 400 and resp.json()["code"] == "invalid_request"
    body = b"[1, 2]"
    resp = signing.post(target(phone_app, UNKNOWN_JOB, body), content=body)
    assert resp.status_code == 400 and resp.json()["code"] == "invalid_request"


@pytest.fixture
def every_status(phone_server, tmp_path):
    """A store holding a running, a queued, a failed and a cancelled job."""
    release = threading.Event()

    def analyze(media_path, out_dir, progress=lambda m: None, **options):
        if "bad" in Path(media_path).name:
            raise RuntimeError("the analysis failed")
        if "slow" in Path(media_path).name:
            release.wait(timeout=30)
        return fake_analyze(media_path, out_dir, progress=progress, **options)

    store = JobStore(tmp_path / "workspace", analyze_fn=analyze, corpus=None)

    def media(name):
        path = tmp_path / name
        path.write_bytes(b"RIFF fake media")
        return path

    failed = store.create(media("bad.wav"))
    wait_until(lambda: store.get(failed.id).status == "error")
    running = store.create(media("slow.wav"))
    wait_until(lambda: store.get(running.id).status == "running")
    queued = store.create(media("next.wav"))
    cancelled = store.create(media("later.wav"))
    store.cancel(cancelled.id, now_if_queued=True)
    app, signing, _ = phone_server(store)
    yield app, signing, store, {"running": running.id, "queued": queued.id,
                                "error": failed.id, "cancelled": cancelled.id}
    release.set()


def test_only_a_finished_analysis_is_deleted(every_status):
    app, signing, store, jobs = every_status
    for status, job_id in jobs.items():
        assert store.get(job_id).status == status
        resp = delete_finished(signing, app, job_id)
        assert resp.status_code == 409, (status, resp.text)
        assert resp.json() == {"detail": "Only a finished analysis can be deleted from a phone.",
                               "code": "not_finished"}
        assert store.get(job_id).status == status


def test_v1_core_delete_still_refuses_a_finished_job(phone_app, paired, phone_store):
    signing, _, _ = paired
    made = signing.post("/api/phone/jobs/link", json={"client_request_id": KEY2,
                                                      "url": "https://youtu.be/abc123def45"})
    job_id = made.json()["job"]["id"]
    done(phone_store, job_id)
    resp = signing.delete(f"/api/phone/jobs/{job_id}")
    assert resp.status_code == 409 and resp.json()["code"] == "not_deletable"
    assert phone_store.get(job_id).status == "done"


# --- the signature covers the target and the body ----------------------------------------------

def _rejected(resp) -> None:
    assert resp.status_code == 401, resp.text
    assert resp.json()["code"] == "credential_rejected"


def test_unsigned_and_replayed_requests_are_refused(phone_app, paired, phone_store, media,
                                                    fake_clock):
    _, device_id, key = paired
    job_id = finished_job(phone_store, media)
    client = lan(phone_app)
    body = body_of()
    path = target(phone_app, job_id, body)
    _rejected(client.post(path, content=body))
    header = sign_header(device_id, key, "POST", path, int(fake_clock()), "a" * 32)
    first = client.post(path, content=body, headers={"Authorization": header})
    assert first.status_code == 200 and first.json()["already_gone"] is False
    _rejected(client.post(path, content=body, headers={"Authorization": header}))


def test_a_library_id_changed_after_signing_is_refused(phone_app, paired, phone_store, media,
                                                       fake_clock):
    _, device_id, key = paired
    job_id = finished_job(phone_store, media)
    body = body_of()
    signed = target(phone_app, job_id, body, library_id="lib_" + "c" * 26)
    header = sign_header(device_id, key, "POST", signed, int(fake_clock()), "b" * 32)
    sent = target(phone_app, job_id, body)                 # the current library id
    _rejected(lan(phone_app).post(sent, content=body, headers={"Authorization": header}))
    assert phone_store.get(job_id).status == "done"


def test_a_body_changed_after_signing_or_without_its_hash_is_refused(phone_app, paired,
                                                                     phone_store, media):
    signing, _, _ = paired
    job_id = finished_job(phone_store, media)
    signed_body, sent_body = body_of(KEY), body_of(KEY2)
    path = target(phone_app, job_id, signed_body)
    _rejected(signing.post(path, content=sent_body))
    twice = target(phone_app, job_id, signed_body) + f"&body_sha256={'0' * 64}"
    for resp in (delete_finished(signing, phone_app, job_id, body_sha256=""),
                 delete_finished(signing, phone_app, job_id, body_sha256="A" * 64),
                 delete_finished(signing, phone_app, job_id, body_sha256="0" * 63),
                 signing.post(twice, content=signed_body)):
        _rejected(resp)
        # refused before the body is read: the connection closes after it (4.7)
        assert resp.headers["connection"] == "close"
        assert resp.headers["www-authenticate"] == "PT1"
    assert phone_store.get(job_id).status == "done"


def test_phone_access_off_and_unapproved_addresses(phone_app, paired, phone_store, media,
                                                   fake_clock, isolated_config, tmp_path):
    signing, device_id, key = paired
    job_id = finished_job(phone_store, media)
    # a LAN request that arrives on an address that is not approved
    elsewhere = lan(phone_app, base_url="http://198.51.100.1:8000",
                    client=("198.51.100.20", 50000))
    elsewhere.auth = signing.auth
    resp = delete_finished(elsewhere, phone_app, job_id)
    assert resp.status_code == 403 and resp.json()["code"] == "lan_forbidden"
    # a server without phone access has no such route
    off = create_app(store=phone_store, web_dist=tmp_path / "nb", allowed_roots=[tmp_path])
    resp = loopback(off).post(f"/api/phone/jobs/{job_id}/delete-finished", content=body_of())
    assert resp.status_code == 403 and resp.json()["code"] == "phone_access_off"
    # turned off live: loopback signers get phone_access_off
    ServerIdentity(ConfigDir(isolated_config), fake_clock).turn_off()
    fake_clock.advance(1)
    local = loopback(phone_app)
    local.auth = PT1Auth(device_id, key, fake_clock)
    resp = delete_finished(local, phone_app, job_id)
    assert resp.status_code == 403 and resp.json()["code"] == "phone_access_off"
    assert phone_store.get(job_id).status == "done"


def test_the_json_body_rules_apply(phone_app, paired):
    signing, _, _ = paired
    path = target(phone_app, UNKNOWN_JOB, body_of())
    resp = signing.post(path, content=b"x" * (16 * 1024 + 1))
    assert resp.status_code == 413 and resp.json()["code"] == "too_large"

    def chunks():
        yield body_of()

    resp = signing.post(path, content=chunks())                 # chunked: no length
    assert resp.status_code == 411 and resp.json()["code"] == "length_required"


def test_a_body_nested_deeper_than_the_parser_is_malformed(phone_app, paired, phone_store,
                                                           media):
    signing, _, _ = paired
    job_id = finished_job(phone_store, media)
    deep = b"[" * 16000                       # under 16 KiB, deeper than json.loads goes
    resp = signing.post(target(phone_app, job_id, deep), content=deep,
                        headers={"Content-Type": "application/json"})
    assert resp.status_code == 400, resp.text
    assert resp.json()["code"] == "invalid_request"
    assert phone_store.get(job_id).status == "done"


# --- the rate limit (4.7) ------------------------------------------------------------------------

def test_twenty_deletions_per_phone_in_any_ten_minutes(phone_app, paired, phone_store, media,
                                                       fake_clock):
    signing, _, _ = paired
    for index in range(20):
        fake_clock.advance(1)
        resp = delete_finished(signing, phone_app, UNKNOWN_JOB)
        assert resp.status_code == 200, (index, resp.text)
    refused = delete_finished(signing, phone_app, UNKNOWN_JOB)
    assert refused.status_code == 429
    assert refused.json()["code"] == "rate_limited"
    assert refused.headers["retry-after"] == str(600 - 19)      # until the first one leaves
    assert refused.headers["connection"] == "close"            # the body was not read (4.7)
    # counted before the job is looked up: a real deletion is refused too
    job_id = finished_job(phone_store, media)
    assert delete_finished(signing, phone_app, job_id).status_code == 429
    assert phone_store.get(job_id).status == "done"
    # another phone is not affected
    other, _ = paired_client(phone_app, fake_clock, name="Pixel 7")
    assert delete_finished(other, phone_app, job_id).json()["already_gone"] is False
    # the window frees itself
    fake_clock.advance(600 - 19)
    assert delete_finished(signing, phone_app, UNKNOWN_JOB).status_code == 200


# --- the audit line (6.11, 3.3) ------------------------------------------------------------------

@pytest.fixture
def uvicorn_logging():
    """uvicorn's own logging configuration, as `phonotrainer ui` runs under it."""
    logging.config.dictConfig(uvicorn.config.LOGGING_CONFIG)
    yield
    for name in ("uvicorn", "uvicorn.error", "uvicorn.access"):
        logger = logging.getLogger(name)
        logger.handlers.clear()
        logger.propagate = True


def test_the_audit_line_shows_in_the_terminal(uvicorn_logging, phone_server, tmp_path, capfd,
                                              fake_clock, isolated_config):
    store = JobStore(tmp_path / "workspace", analyze_fn=fake_analyze, corpus=None)
    app, signing, device_id = phone_server(store, name="Lab phone")
    media = tmp_path / "Secret title clip.wav"
    media.write_bytes(b"RIFF fake media")
    deleted = finished_job(store, media)
    result_dir = tmp_path / "elsewhere" / "out"
    result_dir.mkdir(parents=True)
    (result_dir / "analysis.json").write_text(json.dumps(mk_analysis("Secret title.wav")),
                                              encoding="utf-8")
    imported = store.import_dir(result_dir).id
    capfd.readouterr()
    assert delete_finished(signing, app, deleted, key=KEY).status_code == 200
    assert delete_finished(signing, app, imported, key=KEY2).status_code == 200
    assert delete_finished(signing, app, deleted, key=KEY).status_code == 200
    err = capfd.readouterr().err
    short = short_id(device_id)
    assert len(short) == 12
    lines = [line for line in err.splitlines() if line.startswith("Phone deletion:")]
    assert lines == [
        f"Phone deletion: job {deleted} deleted by Lab phone ({short}), request {KEY[:8]}",
        f"Phone deletion: job {imported} removed from the list by Lab phone ({short}), "
        f"request {KEY2[:8]}",
        f"Phone deletion: job {deleted} already gone by Lab phone ({short}), request {KEY[:8]}",
    ]
    # the short id is the one `phonotrainer phone list` prints (and `revoke` accepts)
    listed = CliRunner().invoke(main, ["phone", "list"], catch_exceptions=False).output
    assert f"Lab phone   {short}   paired" in listed
    text = "\n".join(lines)
    for secret in ("Secret title", "192.0.2.", str(tmp_path), "elsewhere", Path.home().name,
                   getpass.getuser(), "pt1_"):
        assert secret not in text


class _Collect(logging.Handler):
    def __init__(self):
        super().__init__(logging.INFO)
        self.lines: list[str] = []

    def emit(self, record: logging.LogRecord) -> None:
        self.lines.append(record.getMessage())


def test_no_audit_line_for_a_refused_deletion(phone_app, paired, phone_store, media):
    # The handler sits on the audit logger itself: the app's lifespan keeps that
    # logger out of the root logger (propagate = False), where caplog listens.
    signing, _, _ = paired
    job_id = finished_job(phone_store, media)
    collect = _Collect()
    audit_logger = logging.getLogger("phonotrainer.audit")
    audit_logger.addHandler(collect)
    try:
        refused = [
            delete_finished(signing, phone_app, job_id, library_id="lib_" + "d" * 26),
            delete_finished(signing, phone_app, job_id, server_id="srv_" + "d" * 26),
            delete_finished(signing, phone_app, "bad-id"),
        ]
        assert [r.status_code for r in refused] == [409, 409, 400]
        assert collect.lines == []
        # the same handler does see an accepted deletion: the check above can fail
        assert delete_finished(signing, phone_app, job_id).status_code == 200
        assert [line.split(" by ")[0] for line in collect.lines] == [
            f"Phone deletion: job {job_id} deleted"]
    finally:
        audit_logger.removeHandler(collect)


def test_the_audit_logger_propagates_again_after_the_last_app_stops(monkeypatch):
    audit_logger = logging.getLogger("phonotrainer.audit")
    assert audit_mod._handler is None               # no app of an earlier test still runs
    monkeypatch.setattr(audit_logger, "propagate", True)
    before = (True, list(audit_logger.handlers))
    audit_mod.install()
    audit_mod.install()
    assert audit_logger.propagate is False
    audit_mod.uninstall()
    assert audit_logger.propagate is False         # one app still runs
    audit_mod.uninstall()
    assert (audit_logger.propagate, list(audit_logger.handlers)) == before


# --- no path in any answer (S-06) ------------------------------------------------------------

def test_no_path_in_any_answer(phone_app, paired, phone_store, media, tmp_path):
    signing, _, _ = paired
    job_id = finished_job(phone_store, media)
    answers = [delete_finished(signing, phone_app, job_id),
               delete_finished(signing, phone_app, job_id),
               delete_finished(signing, phone_app, "bad-id"),
               delete_finished(signing, phone_app, job_id, library_id="lib_" + "e" * 26)]
    for resp in answers:
        text = resp.text
        assert str(tmp_path) not in text and json.dumps(str(tmp_path))[1:-1] not in text
        assert Path.home().name not in text and media.name not in text
