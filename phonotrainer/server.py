"""Local HTTP API exposing the pipeline to the React interface.

`phonotrainer ui` starts this server: it serves the compiled SPA (`web/dist`)
and a minimal REST API on top of `jobs.JobStore`. Everything is local
(localhost); audio is served with Range support so the player can seek.

    GET    /api/health
    GET    /api/reference                phenomenon taxonomy (single source)
    GET    /api/jobs                     list of analyses
    POST   /api/jobs                     analyze a local file by path
    POST   /api/jobs/upload              analyze an uploaded file
    POST   /api/jobs/import              register an existing out/
    GET    /api/jobs/{id}                status + progress log
    DELETE /api/jobs/{id}                delete (imported data is left alone)
    POST   /api/jobs/{id}/cancel
    GET    /api/jobs/{id}/analysis|audio|media|report
    GET    /api/jobs/{id}/review         saved review.json
    GET    /api/jobs/{id}/review/sample  prioritized sample (n, seed)
    PUT    /api/jobs/{id}/review         save verdicts
    GET    /api/jobs/{id}/contour        native pitch contour of a span (start, end)
    POST   /api/jobs/{id}/compare        a learner's take against a span (nothing is kept)
    GET    /api/browse                   file browser (under $HOME)
    WS     /ws/jobs                      analysis state pushed live
    GET    /api/progress/practice        shared practice history (loopback only)
    POST   /api/progress/practice        add answers, a baseline or a reset
           /api/phone/*                  the Android client (phonotrainer/phone/)
"""

from __future__ import annotations

import asyncio
import json
import os
import sys
from contextlib import asynccontextmanager
from pathlib import Path, PureWindowsPath
from typing import Literal, get_args
from urllib.parse import urlparse

import anyio
from fastapi import (FastAPI, File, Form, HTTPException, Query, Request,
                     UploadFile, WebSocket, WebSocketDisconnect)
from fastapi.exception_handlers import request_validation_exception_handler
from fastapi.exceptions import RequestValidationError
from fastapi.responses import FileResponse, HTMLResponse, JSONResponse, Response
from pydantic import BaseModel, Field, ValidationError
from starlette.datastructures import UploadFile as FormFile

from . import __version__, ipa_maps, learner_audio, metrics as metrics_mod, phenomena, report
from . import review as review_mod, separation
from .db import DEFAULT_DB, Corpus
from .jobs import DOWNLOAD_DIR, MEDIA_SUFFIXES, MEDIA_TYPES, JobError, JobNotFound, JobStore
from .phone import audit as phone_audit
from .phone.access import LoopbackHostGuard, PhoneAccessMiddleware, is_file_body, is_phone_path
from .phone.config import config_dir
from .phone.errors import PhoneError, error_response
from .phone.progress import SharedProgressSettings
from .phone.settings import PhoneSettings
from .phones_real import ENGINE_ALIASES

DEFAULT_WORKSPACE = Path("workspace")
WEB_DIST = Path(__file__).resolve().parents[1] / "web" / "dist"
# MEDIA_TYPES, the closed table of types served for the original file, lives in
# jobs.py next to the media suffixes (the phone artifacts use it too).

MAX_SAMPLE = 500   # cap on words per review sample

# Contract between this API and the SPA. Bump it when adding or changing
# endpoints the interface needs: the SPA is served from disk and is always up to
# date, but the process answering may be an old one left open —and then the
# interface asked for routes that did not exist and showed "Method Not Allowed".
#   2: /ws/jobs — the interface no longer polls /api/jobs
#   3: verdict and family keys renamed to English
#   4: timit61 engine, dialogue track (/audio?track=dialogue), practice and
#      metrics in /api/reference, /api/corpus/metrics
#   5: record yourself: /api/jobs/{id}/contour, /api/jobs/{id}/compare and the
#      recording limits in /api/reference
#   6: the Android client's API under /api/phone/ (phone access, pairing, signed
#      requests, the library listing, artifacts, links, uploads, cancel, delete,
#      re-run, the phone channel, discovery) and the downloader hardening;
#      nothing the browser uses changed
#   7: v1-complete for phones: deleting a finished analysis from a phone and
#      shared progress (/api/phone/progress/*, and the browser's loopback-only
#      /api/progress/practice), signed bodies and `not_before`; later
#      capabilities (renditions, resumable uploads, record yourself for
#      phones) turn on within 7 through their health.capabilities flags
API_VERSION = 7

# Room for the multipart envelope and the two span fields around the recording.
FORM_OVERHEAD_BYTES = 64 * 1024
# Measuring a take is CPU work (ffmpeg + two pitch passes): at most this many at once.
TAKE_CONCURRENCY = 2

# What each phone engine is, for whoever picks one in the interface. The
# licensing line is not decoration: the default engine's training data is not
# free for every use, and the choice belongs to the user.
ENGINE_NOTES = {
    "timit61": "Narrow phonetic recognizer (TIMIT-61): hears flaps, glottal stops, "
               "unreleased stops and weak forms. Weights Apache-2.0; trained on TIMIT "
               "(LDC), whose data is licensed for non-commercial research.",
    "espeak": "The original engine (wav2vec2 trained on espeak-ng transcriptions). "
              "Unrestricted training data, but it tends to hear the dictionary form "
              "instead of what was said.",
}


class Options(BaseModel):
    """Pipeline options; the names match `pipeline.analyze`."""

    whisper_model: Literal["tiny", "base", "small", "medium"] = "small"
    # "wav2vec2" = the espeak engine's old name, still accepted for old jobs
    phone_engine: Literal["timit61", "espeak", "wav2vec2"] = "timit61"
    language: str = "en"
    # None = the engine's default: on for espeak, off for timit61
    attraction: bool | None = None
    separate_dialogue: bool = separation.DEFAULT_ENABLED


class AnalyzeRequest(BaseModel):
    path: str = Field(..., description="Local path of the video or audio file")
    options: Options = Options()


class ImportRequest(BaseModel):
    path: str = Field(..., description="Directory holding an analysis.json")


class YoutubeRequest(BaseModel):
    url: str = Field(..., description="Video URL (YouTube or any other yt-dlp site)")
    options: Options = Options()
    audio_only: bool = Field(False, description="Download the audio only (faster)")


class Verdict(BaseModel):
    segment: int
    word_idx: int
    verdict: Literal["ok", "wrong", "unsure"]
    note: str = ""


class ReviewRequest(BaseModel):
    seed: int = review_mod.DEFAULT_SEED
    verdicts: list[Verdict] = []


def build_reference() -> dict:
    """The backend's vocabulary: phenomena, pipeline options and review
    settings (`GET /api/reference`, and byte for byte `GET /api/phone/reference`).
    The interfaces consume them as they are and keep no copies."""
    return {
        "api_version": API_VERSION,
        "families": [
            {"key": key, "label": label,
             "members": report.FAMILY_MEMBERS[key],
             "member_labels": [report.PHENOMENON_LABEL[m]
                               for m in report.FAMILY_MEMBERS[key]]}
            for key, label in report.FAMILY_LABEL.items()
        ],
        "family_of": report.FAMILY_OF,
        "labels": report.PHENOMENON_LABEL,
        "descriptions": report.PHENOMENON_DESCRIPTION,
        # to hear only, or to say too: per label and per lexical reduced form
        "practice": report.PHENOMENON_PRACTICE,
        "lexical_practice": report.LEXICAL_PRACTICE,
        "link_types": list(phenomena.LINK_TYPES),
        # IPA symbols longer than one character (aɪ, tʃ, ɑːɹ…): without them
        # the browser would split "aɪ" in two when tokenizing the dictionary
        # form.
        "ipa_tokens": sorted(
            (t for t in ipa_maps.ENGLISH_INVENTORY if len(t) > 1),
            key=len, reverse=True,
        ),
        "verdicts": list(review_mod.VERDICTS),
        # what summary.metrics and /api/corpus/metrics are compared against
        "metrics_reference": metrics_mod.REFERENCE,
        "metric_labels": metrics_mod.METRIC_LABELS,
        "options": {
            "whisper_models": list(get_args(Options.model_fields["whisper_model"].annotation)),
            "phone_engines": [
                e for e in get_args(Options.model_fields["phone_engine"].annotation)
                if e not in ENGINE_ALIASES
            ],
            "phone_engine_notes": ENGINE_NOTES,
            "defaults": Options().model_dump(),
        },
        "review": {
            "default_n": review_mod.DEFAULT_N,
            "default_seed": review_mod.DEFAULT_SEED,
            "max_n": MAX_SAMPLE,
        },
        # record yourself: the interface stops recording at max_seconds
        "recording": {
            "max_seconds": learner_audio.MAX_TAKE_S,
            "min_seconds": learner_audio.MIN_TAKE_S,
            "max_bytes": learner_audio.MAX_UPLOAD_BYTES,
            "max_span_seconds": learner_audio.MAX_SPAN_S,
            "accepted_types": sorted(learner_audio.CONTAINER_OF_TYPE),
        },
    }


def create_app(workspace: str | Path = DEFAULT_WORKSPACE,
               store: JobStore | None = None,
               web_dist: str | Path | None = None,
               allowed_roots: list[str | Path] | None = None,
               db_path: str | Path = DEFAULT_DB,
               download_dir: str | Path = DOWNLOAD_DIR,
               phone: PhoneSettings | None = None,
               shared_progress: SharedProgressSettings | None = None) -> FastAPI:
    """The app. `allowed_roots` bounds which part of the disk can be touched
    from the browser (browsing, analyzing, importing): by default $HOME and the
    working directory. The CLI does not go through here and has no such
    limit.

    `phone` turns phone access on for this app (the Android client's API,
    `phonotrainer/phone/`). Without it the app never touches the phone
    configuration directory and every route behaves as before; only
    `/api/phone/hello` exists, saying phone access is off.

    `shared_progress` gives the app the shared practice history and Saved list
    (`phone/progress.py`) and the browser's loopback-only
    `GET`/`POST /api/progress/practice`; with `phone` and without it, it is
    derived from the phone settings. Without either the app has no such
    route and touches no configuration directory; with it, no file is created
    before the first write.
    """

    @asynccontextmanager
    async def lifespan(app: FastAPI):
        # The terminal lines of deletions from phones and of resets (every mode).
        phone_audit.install()
        if app.state.progress is not None:
            app.state.progress.start()        # a deleted job's Saved entries go with it
        if app.state.phone is not None:
            app.state.phone.start()
        try:
            yield
        finally:
            if app.state.phone is not None:
                app.state.phone.stop()
            if app.state.progress is not None:
                app.state.progress.stop()
            # Ctrl-C: flag the cancellation and let go of the (daemon) worker thread.
            app.state.store.shutdown()
            if app.state.store.corpus is not None:
                app.state.store.corpus.close()
            phone_audit.uninstall()

    app = FastAPI(title="PhonoTrainer", version=__version__, docs_url="/api/docs",
                  openapi_url="/api/openapi.json", lifespan=lifespan)
    app.state.store = store or JobStore(workspace, corpus=Corpus(db_path),
                                        download_dir=download_dir)
    app.state.web_dist = Path(web_dist) if web_dist else WEB_DIST
    roots = [Path(root).expanduser().resolve()
             for root in (allowed_roots or [Path.home(), Path.cwd()])]
    # `root.parent == root`: "/", and on Windows a drive root or a share root,
    # which `Path("/")` never equals there ("/" itself resolves to the drive).
    if any(root.parent == root for root in roots):
        raise ValueError("a drive or share root as an allowed root would disable the "
                         "confinement" if sys.platform == "win32" else
                         '"/" as an allowed root would disable the confinement')
    app.state.roots = roots
    app.state.phone = None
    if phone is not None:
        from .phone.runtime import PhoneRuntime

        app.state.phone = PhoneRuntime(phone, app.state.store, api_version=API_VERSION,
                                       reference=build_reference)
    if shared_progress is None and phone is not None:
        shared_progress = SharedProgressSettings(config_dir=phone.config_dir, clock=phone.clock)
    app.state.progress = None
    if shared_progress is not None:
        from .phone.progress import SharedProgress

        app.state.progress = SharedProgress(shared_progress, app.state.store)

    @app.middleware("http")
    async def same_origin_only(request: Request, call_next):
        """No page on the internet should be able to queue analyses on your machine.

        A `multipart` upload is a "simple" request: the browser sends it without
        a preflight, so CORS does not stop it. `Sec-Fetch-Site` does say where
        it came from, and every current browser sends it (curl and the tests do
        not).
        """
        site = request.headers.get("sec-fetch-site")
        if request.method not in ("GET", "HEAD") and site not in (None, "same-origin", "none"):
            return JSONResponse({"detail": "cross-origin request"}, status_code=403)
        return await call_next(request)

    @app.exception_handler(JobNotFound)
    def _job_not_found(request: Request, exc: JobNotFound):   # noqa: ARG001
        return JSONResponse({"detail": str(exc)}, status_code=404)

    @app.exception_handler(JobError)
    def _job_error(request: Request, exc: JobError):          # noqa: ARG001
        return JSONResponse({"detail": str(exc)}, status_code=400)

    @app.exception_handler(learner_audio.TakeError)
    def _take_error(request: Request, exc: learner_audio.TakeError):  # noqa: ARG001
        # `detail` stays a sentence like every other error; `code` is for the UI.
        return JSONResponse({"detail": exc.message, "code": exc.code},
                            status_code=exc.status)

    # Phone routes answer {"detail", "code"}; every other route keeps FastAPI's
    # 422 list exactly as before.
    @app.exception_handler(PhoneError)
    def _phone_error(request: Request, exc: PhoneError):
        response = exc.response()
        if is_file_body(request.method, request.url.path):
            # Refused before its file was read (a signature, an unknown key):
            # close instead of letting the phone send megabytes for nothing.
            response.headers["Connection"] = "close"
        return response

    @app.exception_handler(RequestValidationError)
    async def _validation_error(request: Request, exc: RequestValidationError):
        if is_phone_path(request.url.path):
            return error_response(400, "invalid_request")
        return await request_validation_exception_handler(request, exc)

    def _store() -> JobStore:
        return app.state.store

    def _job(job_id: str):
        return _store().get(job_id)

    def _inside_roots(path: Path) -> bool:
        return any(path == root or root in path.parents for root in app.state.roots)

    def _resolve(path_str: str) -> Path | None:
        """A non-existent `~user`, NUL bytes…: user input, not a 500.

        On Windows, None for a path outside the roots, known from its text
        alone: resolving a share (\\\\host\\share), a pipe or a device opens it
        (an SMB connection, an NTLM handshake) before any check, and a GET is
        all a web page needs to make the browser ask for one."""
        if sys.platform == "win32" and len(path_str) >= 2 and path_str[0] == path_str[-1] == '"':
            # Explorer's "Copy as path" wraps the path in double quotes, a
            # character no Windows file name can hold.
            path_str = path_str[1:-1]
        try:
            path = Path(path_str)
            if sys.platform == "win32":
                if _unknown_home(path):
                    raise HTTPException(400, f"invalid path: {path_str}")
                if not _lexically_inside(path.expanduser(), app.state.roots):
                    return None
            return path.expanduser().resolve()
        except (OSError, ValueError, RuntimeError) as exc:
            raise HTTPException(400, f"invalid path: {path_str}") from exc

    def _checked(path_str: str, *, want_dir: bool) -> Path:
        """A path the user picks from the browser, already validated."""
        path = _resolve(path_str)
        if path is None or not _inside_roots(path):
            raise HTTPException(
                403, "for safety the interface only opens files inside "
                     + " or ".join(str(root) for root in app.state.roots))
        if want_dir and not path.is_dir():
            raise HTTPException(400, f"not a directory: {path}")
        if not want_dir:
            if not path.is_file():
                raise HTTPException(400, f"file does not exist: {path}")
            if path.suffix.lower() not in MEDIA_SUFFIXES:
                raise HTTPException(
                    400, f"does not look like a video or an audio file: {path.name}")
        return path

    def _artifact(job_id: str, name: str) -> Path:
        path = _job(job_id).artifact(name)
        if path is None:
            raise HTTPException(404, f"{name} does not exist yet for {job_id}")
        return path

    def _read_json(path: Path) -> dict:
        try:
            return json.loads(path.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError) as exc:
            raise HTTPException(
                400, f"unreadable {path.name} in {path.parent}: {exc}") from exc

    def _analysis(job_id: str) -> dict:
        analysis = _read_json(_artifact(job_id, "analysis.json"))
        if not isinstance(analysis, dict) or not isinstance(analysis.get("segments"), list):
            raise HTTPException(400, "analysis.json does not have the expected shape")
        return analysis

    # --- meta ---------------------------------------------------------------
    @app.get("/api/health")
    def health() -> dict:
        return {"ok": True, "version": __version__, "api_version": API_VERSION,
                "workspace": str(_store().root.resolve()),
                "web_built": (app.state.web_dist / "index.html").is_file()}

    @app.get("/api/reference")
    def reference() -> dict:
        """The backend's vocabulary: phenomena, pipeline options and review
        settings. The UI consumes them as they are, it keeps no copies."""
        return build_reference()

    # --- jobs ---------------------------------------------------------------
    @app.get("/api/jobs")
    def list_jobs() -> list[dict]:
        return [j.to_public() for j in _store().list()]

    @app.post("/api/jobs", status_code=201)
    def create_job(req: AnalyzeRequest) -> dict:
        path = _checked(req.path, want_dir=False)
        return _store().create(path, options=req.options.model_dump()).to_public(full=True)

    @app.post("/api/jobs/upload", status_code=201)
    def upload_job(file: UploadFile = File(...), options: str = Form("{}")) -> dict:
        try:
            opts = Options.model_validate(json.loads(options or "{}"))
        except (json.JSONDecodeError, ValidationError, TypeError) as exc:
            raise HTTPException(400, f"invalid options: {exc}") from exc

        # Same rule as when analyzing by path: video or audio only.
        name = Path(file.filename or "").name
        if not name or Path(name).suffix.lower() not in MEDIA_SUFFIXES:
            raise HTTPException(
                400, f"does not look like a video or an audio file: {file.filename!r}")

        def writer(dest: Path) -> None:
            with dest.open("wb") as fh:
                while chunk := file.file.read(1 << 20):
                    fh.write(chunk)

        job = _store().adopt_upload(name, writer, opts.model_dump())
        return job.to_public(full=True)

    @app.post("/api/jobs/youtube", status_code=201)
    def youtube_job(req: YoutubeRequest) -> dict:
        from .download import is_url

        if not is_url(req.url):
            raise HTTPException(400, f"does not look like a URL: {req.url}")
        job = _store().create_from_url(req.url, options=req.options.model_dump(),
                                       audio_only=req.audio_only)
        return job.to_public(full=True)

    @app.post("/api/jobs/import", status_code=201)
    def import_job(req: ImportRequest) -> dict:
        return _store().import_dir(_checked(req.path, want_dir=True)).to_public(full=True)

    # --- corpus (SQLite index across analyses) -------------------------------
    def _corpus() -> Corpus:
        corpus = _store().corpus
        if corpus is None:
            raise HTTPException(503, "this server is running without a corpus")
        return corpus

    @app.get("/api/corpus/stats")
    def corpus_stats() -> dict:
        return _corpus().stats()

    @app.get("/api/corpus/metrics")
    def corpus_metrics() -> dict:
        """How much of the corpus is reduced, pooled token by token, next to the
        report's reference values."""
        return {**_corpus().metrics(), "reference": metrics_mod.REFERENCE}

    @app.get("/api/corpus/analyses")
    def corpus_analyses() -> dict:
        """What the corpus is made of: without this, "3 analyses" may be the
        same video three times and the global figures mislead."""
        return {"items": _corpus().analyses()}

    @app.get("/api/corpus/occurrences")
    def corpus_occurrences(phenomenon: str | None = None, word: str | None = None,
                           analysis: str | None = None,
                           limit: int = Query(100, ge=1, le=1000)) -> dict:
        corpus = _corpus()
        rows = corpus.occurrences(phenomenon=phenomenon, word=word,
                                  analysis_id=analysis, limit=limit)
        total = corpus.count_occurrences(phenomenon=phenomenon, word=word,
                                         analysis_id=analysis)
        return {"phenomenon": phenomenon, "word": word, "total": total, "items": rows}

    @app.get("/api/corpus/variants")
    def corpus_variants(word: str) -> dict:
        """How a word has actually been pronounced across the whole corpus."""
        return {"word": word, "variants": _corpus().word_variants(word)}

    @app.get("/api/jobs/{job_id}")
    def get_job(job_id: str) -> dict:
        return _job(job_id).to_public(full=True)

    @app.delete("/api/jobs/{job_id}", status_code=204)
    def delete_job(job_id: str) -> None:
        _store().delete(job_id)

    @app.post("/api/jobs/{job_id}/cancel")
    def cancel_job(job_id: str) -> dict:
        return _store().cancel(job_id).to_public(full=True)

    # --- live state (WebSocket: the interface does not poll) ------------------
    def _ws_origin_allowed(ws: WebSocket) -> bool:
        """A WebSocket does NOT go through CORS: without this filter any page
        open in the browser could read your list of analyses. We accept clients
        with no Origin (curl, tests), loopback origins (the SPA and Vite's
        proxy) and the very host they connected to."""
        origin = ws.headers.get("origin")
        if origin is None:
            return True
        host = urlparse(origin).hostname
        return host in ("localhost", "127.0.0.1", "::1") or host == ws.url.hostname

    @app.websocket("/ws/jobs")
    async def jobs_ws(ws: WebSocket) -> None:
        """Initial snapshot + "job" / "deleted" events as the store changes.

        The store listener only queues the id, and the state is re-read here at
        SEND time rather than when the event happened: every message carries the
        complete, fresh job, so applying them is idempotent and they can never
        make the client go backwards (a stale event just resends the current
        state).
        """
        if not _ws_origin_allowed(ws):
            await ws.close(code=1008)   # policy violation
            return
        await ws.accept()
        loop = asyncio.get_running_loop()
        pending: asyncio.Queue[tuple[str, str]] = asyncio.Queue()

        def on_store_event(event: str, job_id: str) -> None:
            # Called from the worker thread: hop over to the asyncio loop.
            loop.call_soon_threadsafe(pending.put_nowait, (event, job_id))

        unsubscribe = _store().subscribe(on_store_event)

        async def publish(scope: anyio.CancelScope) -> None:
            try:
                await ws.send_json({
                    "type": "snapshot",
                    "jobs": [j.to_public(full=True) for j in _store().list()],
                })
                while True:
                    event, job_id = await pending.get()
                    if event == "deleted":
                        await ws.send_json({"type": "deleted", "id": job_id})
                        continue
                    try:
                        job = _store().get(job_id)
                    except JobNotFound:
                        continue   # deleted in the meantime: its "deleted" comes next
                    await ws.send_json({"type": "job", "job": job.to_public(full=True)})
            except (WebSocketDisconnect, RuntimeError):
                pass               # the socket went away mid-send: same as leaving
            scope.cancel()

        async def until_disconnect(scope: anyio.CancelScope) -> None:
            # The client never talks; reading is how its leaving is noticed. A
            # handler that only sent sat in `pending.get()` forever once the tab
            # closed, and uvicorn's shutdown waited for it: Ctrl-C hung.
            try:
                while (await ws.receive())["type"] != "websocket.disconnect":
                    pass
            except (WebSocketDisconnect, RuntimeError):
                pass
            scope.cancel()

        # An anyio task group, not bare asyncio tasks: the server (and the test
        # client) cancel this handler through an anyio cancel scope, and native
        # tasks awaited with asyncio.wait/gather let that cancellation leak out
        # of the scope — the test client's teardown then failed with
        # CancelledError about one time in five.
        try:
            async with anyio.create_task_group() as tg:
                tg.start_soon(publish, tg.cancel_scope)
                tg.start_soon(until_disconnect, tg.cancel_scope)
        finally:
            unsubscribe()

    # --- artifacts ----------------------------------------------------------
    @app.get("/api/jobs/{job_id}/analysis")
    def get_analysis(job_id: str) -> FileResponse:
        return FileResponse(_artifact(job_id, "analysis.json"),
                            media_type="application/json")

    @app.get("/api/jobs/{job_id}/audio")
    def get_audio(job_id: str, track: Literal["mix", "dialogue"] = "mix") -> FileResponse:
        # Starlette's FileResponse answers Range requests → seeking in <audio>.
        # "dialogue" is the separated speech the analysis actually read — only if
        # its meta says separation ran for it (not a leftover from an earlier run).
        if track == "dialogue":
            path = _job(job_id).dialogue_audio()
            if path is None:
                raise HTTPException(404, f"{job_id} has no separated dialogue")
            return FileResponse(path, media_type="audio/wav")
        return FileResponse(_artifact(job_id, "audio.wav"), media_type="audio/wav")

    @app.get("/api/jobs/{job_id}/media")
    def get_media(job_id: str) -> FileResponse:
        job = _job(job_id)
        path = Path(job.media_path) if job.media_path else None
        if path is None or not path.is_file():
            raise HTTPException(404, "this analysis has no original file")
        return FileResponse(path,
                            media_type=MEDIA_TYPES.get(path.suffix.lower(),
                                                       "application/octet-stream"))

    @app.get("/api/jobs/{job_id}/report", response_class=HTMLResponse)
    def get_report(job_id: str) -> Response:
        # An imported out/ may come from elsewhere: the report is served from an
        # opaque origin (sandbox) so its JS cannot talk to this API.
        headers = {"Content-Security-Policy": "sandbox allow-scripts",
                   "X-Content-Type-Options": "nosniff"}
        # Rendered from analysis.json on every request: an out/ written by an
        # older version carries a report.html that predates the metrics, the
        # practice axis and the new labels. The file on disk is only the fallback.
        try:
            html = report.render_html(_analysis(job_id))
        except Exception:                             # noqa: BLE001
            return FileResponse(_artifact(job_id, "report.html"),
                                media_type="text/html", headers=headers)
        return HTMLResponse(html, headers=headers)

    # --- human review -------------------------------------------------------
    @app.get("/api/jobs/{job_id}/review")
    def get_review(job_id: str) -> dict:
        path = _job(job_id).artifact("review.json")
        if path is None:
            return {"items": [], "sampled": 0, "ok": 0, "wrong": 0, "unsure": 0,
                    "accuracy": None, "seed": review_mod.DEFAULT_SEED}
        saved = _read_json(path)
        # API 3 renamed the verdicts. A review.json written before that carries
        # values this vocabulary no longer has, and handing them to the UI would
        # be worse than losing them: the interface loads a saved review into its
        # state, so the next save would send them straight back and the PUT
        # would reject the whole batch. We drop those entries and recount, so
        # the answer always matches the contract; the file itself is untouched.
        items = [item for item in saved.get("items") or []
                 if item.get("verdict") in review_mod.VERDICTS]
        payload = {"seed": saved.get("seed", review_mod.DEFAULT_SEED),
                   "items": items}
        payload.update(review_mod.summarize(items))
        return payload

    @app.get("/api/jobs/{job_id}/review/sample")
    def sample_review(job_id: str,
                      n: int = Query(review_mod.DEFAULT_N, ge=1, le=MAX_SAMPLE),
                      seed: int = review_mod.DEFAULT_SEED) -> dict:
        sample = review_mod.sample_for_ui(_analysis(job_id), n=n, seed=seed)
        return {"seed": seed, "n": n, "items": sample}

    @app.put("/api/jobs/{job_id}/review")
    def put_review(job_id: str, req: ReviewRequest) -> dict:
        analysis_path = _artifact(job_id, "analysis.json")
        analysis = _read_json(analysis_path)
        try:
            items = review_mod.build_items(
                analysis, [v.model_dump() for v in req.verdicts])
        except ValueError as exc:
            raise HTTPException(400, str(exc)) from exc
        review_mod.save_review(analysis_path, items, seed=req.seed)
        _store().touch(job_id)        # has_review changed: tell the WS clients
        payload = {"seed": req.seed, "items": items}
        payload.update(review_mod.summarize(items))
        return payload

    # --- record yourself (learner takes: measured, compared, never kept) -----
    take_limiter = anyio.CapacityLimiter(TAKE_CONCURRENCY)

    def _native_audio(job_id: str) -> tuple[Path, str]:
        """The audio the analysis itself read: the dialogue stem when separation
        ran (cleaner pitch, and the F0 already in analysis.json comes from it),
        otherwise the mix."""
        job = _job(job_id)
        path = job.dialogue_audio()
        if path is not None:
            return path, "dialogue"
        path = job.artifact("audio.wav")
        if path is None:
            raise HTTPException(404, f"{job_id} has no audio to compare against")
        return path, "mix"

    def _turn(analysis: dict, start: float, end: float) -> tuple[int, tuple[float, float]] | None:
        """The segment (speaker turn) that overlaps [start, end] the most."""
        best, overlap = None, 0.0
        for i, seg in enumerate(analysis["segments"]):
            try:
                s0, s1 = float(seg["start"]), float(seg["end"])
            except (KeyError, TypeError, ValueError):
                continue
            shared = min(s1, end) - max(s0, start)
            if shared > overlap:
                best, overlap = (i, (s0, s1)), shared
        return best

    def _native(job_id: str, start: float, end: float) -> dict:
        learner_audio.check_span(start, end)
        analysis = _analysis(job_id)
        wav, track = _native_audio(job_id)
        turn = _turn(analysis, start, end)
        contour = learner_audio.measure_native(wav, start, end,
                                               turn=turn[1] if turn else None)
        return {**contour, "audio": track, "segment": turn[0] if turn else None}

    @app.get("/api/jobs/{job_id}/contour")
    async def native_contour(job_id: str, start: float, end: float) -> dict:
        """The native pitch contour of a span, measured the way a take is."""
        return await anyio.to_thread.run_sync(_native, job_id, start, end,
                                              limiter=take_limiter)

    @app.post("/api/jobs/{job_id}/compare")
    async def compare_take(job_id: str, request: Request) -> dict:
        """A learner's recording against the span it shadows: both contours and
        a plain-language comparison. Multipart: `file` (the MediaRecorder blob),
        `start`, `end` (seconds, the span that was played).

        The body is read by hand, not through FastAPI's File(): FastAPI parses
        the form before any check runs, and Starlette spools a file part to disk
        with no size limit. Content-Length is required and bounded first;
        uvicorn never reads past it."""
        _job(job_id)                                   # 404 before reading the body
        length = request.headers.get("content-length")
        if length is None:
            raise learner_audio.TakeError("length_required",
                                          "the upload must declare its length", 411)
        try:
            declared = int(length)
        except ValueError as exc:
            raise HTTPException(400, "invalid Content-Length") from exc
        if declared > learner_audio.MAX_UPLOAD_BYTES + FORM_OVERHEAD_BYTES:
            raise learner_audio.TakeError(
                "too_large",
                f"recordings are limited to {learner_audio.MAX_UPLOAD_BYTES // (1024 * 1024)} MB",
                413)
        form = await request.form(max_files=1, max_fields=4)
        try:
            upload = form.get("file")
            if not isinstance(upload, FormFile):
                raise learner_audio.TakeError("missing_file", "no recording was sent", 400)
            start, end = _span_field(form, "start"), _span_field(form, "end")
            data = await upload.read(learner_audio.MAX_UPLOAD_BYTES + 1)
            content_type = upload.content_type
        finally:
            await form.close()                         # removes Starlette's spool file
        learner_audio.check_span(start, end)

        def work() -> dict:
            take = learner_audio.measure_take(data, content_type)   # the likelier failure first
            native = _native(job_id, start, end)
            return {"native": native, "take": take,
                    "comparison": learner_audio.compare(native, take)}

        return await anyio.to_thread.run_sync(work, limiter=take_limiter)

    def _span_field(form, name: str) -> float:
        value = form.get(name)
        try:
            return float(value)
        except (TypeError, ValueError) as exc:
            raise learner_audio.TakeError(
                "bad_span", f"{name} must be a number of seconds", 400) from exc

    # --- file browser -------------------------------------------------------
    @app.get("/api/browse")
    def browse(path: str | None = None) -> dict:
        home = app.state.roots[0]
        target = _resolve(path) if path else Path.cwd().resolve()
        if target is None or not _inside_roots(target):
            target = home            # we never leave the allowed roots
        if not target.is_dir():
            target = target.parent if target.parent.is_dir() else home

        dirs, files = [], []
        try:
            entries = sorted(target.iterdir(), key=lambda p: p.name.lower())
        except PermissionError as exc:
            raise HTTPException(403, f"no permission to read {target}") from exc
        for entry in entries:
            if entry.name.startswith("."):
                continue
            try:
                if entry.is_dir():
                    dirs.append({
                        "name": entry.name, "path": str(entry),
                        "has_analysis": (entry / "analysis.json").is_file(),
                    })
                elif entry.suffix.lower() in MEDIA_SUFFIXES:
                    files.append({"name": entry.name, "path": str(entry),
                                  "size": entry.stat().st_size})
            except OSError:
                continue
        parent = str(target.parent) if _inside_roots(target.parent) else None
        return {"path": str(target), "parent": parent, "home": str(home),
                "dirs": dirs, "files": files}

    # --- phones (before the SPA's catch-all) -----------------------------------
    from .phone import routes as phone_routes

    app.include_router(phone_routes.router if phone is not None else phone_routes.off_router)
    if app.state.progress is not None:
        from .phone.progress import browser_router

        app.include_router(browser_router)    # loopback only, in every mode (6.13)

    # Outermost last: the phone rules wrap the loopback Host rule, which wraps
    # same_origin_only. LoopbackHostGuard is there in every mode (DNS rebinding).
    app.add_middleware(LoopbackHostGuard)
    if app.state.phone is not None:
        app.add_middleware(PhoneAccessMiddleware, runtime=app.state.phone)

    # --- SPA ----------------------------------------------------------------
    @app.get("/{full_path:path}", include_in_schema=False)
    def spa(full_path: str):
        if full_path.startswith("api/"):     # a misspelled API route is a 404
            raise HTTPException(404, f"unknown endpoint: /{full_path}")
        dist = app.state.web_dist
        if sys.platform != "win32" or _plain_relative(full_path):
            candidate = (dist / full_path).resolve()
            if full_path and dist.resolve() in candidate.parents and candidate.is_file():
                return FileResponse(candidate)
        index = dist / "index.html"
        if index.is_file():
            return FileResponse(index, media_type="text/html")
        return HTMLResponse(_NO_BUILD_HTML, status_code=200)

    return app


def _unknown_home(path: Path) -> bool:
    """Windows: `~name` for anyone but this user. POSIX refuses an unknown
    user in `expanduser()`; Windows has no such thing and guesses a sibling of
    this user's profile (C:\\Users\\name), so it is refused without looking."""
    first = path.parts[0] if path.parts else ""
    return (first.startswith("~") and first != "~"
            and PureWindowsPath(os.path.expanduser(first)) != PureWindowsPath(Path.home()))


def _lexically_inside(path: Path, roots: list[Path]) -> bool:
    """Windows: whether `path` lies inside one of the roots, from its text
    alone (GetFullPathNameW reads nothing from the disk; the comparison
    ignores case). A share, a device (\\\\.\\COM1, \\\\.\\pipe\\x) or a \\\\?\\
    path has a drive of its own, so it is only inside a root of the same kind."""
    if "\x00" in str(path):
        raise ValueError("embedded null character")        # abspath would hide it
    full = PureWindowsPath(os.path.abspath(path))
    return any(full == root or root in full.parents for root in map(PureWindowsPath, roots))


def _plain_relative(url_path: str) -> bool:
    """Windows: a URL path the SPA may look up under web/dist. A backslash or a
    leading slash can make it a share (\\\\host\\share) or a device path, a
    colon a drive or an alternate data stream, a reserved name (CON, aux.js)
    a device, and resolving such a path opens it (a connection to another
    host) before the containment check runs."""
    from .phone.uploads import windows_reserved

    return not (url_path.startswith("/") or "\\" in url_path or ":" in url_path
                or "\x00" in url_path
                or any(windows_reserved(part) for part in url_path.split("/")))


_NO_BUILD_HTML = """<!doctype html><meta charset="utf-8">
<title>PhonoTrainer — interface not built</title>
<style>body{font:15px/1.6 system-ui;max-width:640px;margin:60px auto;padding:0 20px;
color-scheme:light dark}code{background:#8883;padding:1px 5px;border-radius:4px}</style>
<h1>The interface has not been built</h1>
<p>The API already works (<a href="/api/docs">/api/docs</a>). For the interface:</p>
<pre><code>cd web &amp;&amp; npm install &amp;&amp; npm run build</code></pre>
<p>or, during development, <code>npm run dev</code> (proxying to the backend on this
server's port).</p>
"""


def serve(workspace: str | Path = DEFAULT_WORKSPACE, host: str | None = None,
          port: int = 8000, reload: bool = False, open_browser: bool = True,
          allowed_roots: list[str | Path] | None = None,
          phone: PhoneSettings | None = None) -> None:
    """Start uvicorn with the app (used by `phonotrainer ui`).

    Without `phone`: loopback by default, as before. With it (phone access on,
    or suspended) the default bind address is every IPv4 interface, the browser
    still opens the loopback address, uvicorn's access log is off (it would
    print every client address and path), and `runtime.json` tells
    `phonotrainer phone …` that this server is running.

    uvicorn's proxy headers are off in every mode: PhonoTrainer never runs
    behind a proxy, and with them on any local page could send
    `X-Forwarded-For` and pass for a remote peer, which `LoopbackHostGuard`
    (the DNS-rebinding defence) would then not check.

    With phone access, uvicorn also runs with the HTTP protocol of
    `phone/connections.py` (LAN connections must send their request in time,
    and are counted per peer and per network), and the soft limit of open
    files is raised to the hard one: anyone who can reach the port must not
    be able to exhaust the server's file descriptors.
    """
    import uvicorn

    if host is None:
        host = "0.0.0.0" if phone is not None else "127.0.0.1"
    browse_host = "127.0.0.1" if host in ("0.0.0.0", "::") else host
    if open_browser:
        import threading
        import webbrowser

        timer = threading.Timer(1.2, lambda: webbrowser.open(f"http://{browse_host}:{port}"))
        timer.daemon = True      # it must not delay shutdown on Ctrl-C
        timer.start()

    os.environ["PHONOTRAINER_WORKSPACE"] = str(workspace)
    if allowed_roots:
        os.environ["PHONOTRAINER_ROOTS"] = os.pathsep.join(str(r) for r in allowed_roots)
    # The shared practice history, in every phone-access mode: the browser can
    # share it even with phone access off (nothing is created before a write).
    shared = SharedProgressSettings(
        config_dir=phone.config_dir if phone is not None and phone.config_dir is not None
        else config_dir())
    if phone is None:
        uvicorn.run("phonotrainer.server:app_from_env" if reload
                    else create_app(workspace, allowed_roots=allowed_roots,
                                    shared_progress=shared),
                    host=host, port=port, reload=reload, factory=reload,
                    proxy_headers=False)
        return

    from dataclasses import replace

    from .phone.connections import protocol_path, raise_open_file_limit

    raise_open_file_limit()
    phone = replace(phone, port=port, host=host)
    os.environ["PHONOTRAINER_PHONE_ACCESS"] = "1"
    os.environ["PHONOTRAINER_PORT"] = str(port)
    os.environ["PHONOTRAINER_HOST"] = host
    if phone.config_dir is not None:
        os.environ["PHONOTRAINER_CONFIG_DIR"] = str(phone.config_dir)
    uvicorn.run("phonotrainer.server:app_from_env" if reload
                else create_app(workspace, allowed_roots=allowed_roots, phone=phone,
                                shared_progress=shared),
                host=host, port=port, reload=reload, factory=reload,
                proxy_headers=False, access_log=False, http=protocol_path())


def app_from_env() -> FastAPI:
    """Factory for `uvicorn --reload` (which cannot take an already built app)."""
    roots = os.environ.get("PHONOTRAINER_ROOTS")
    phone = None
    if os.environ.get("PHONOTRAINER_PHONE_ACCESS") == "1":
        port = os.environ.get("PHONOTRAINER_PORT")
        phone = PhoneSettings(port=int(port) if port else None,
                              host=os.environ.get("PHONOTRAINER_HOST") or None)
    return create_app(os.environ.get("PHONOTRAINER_WORKSPACE", DEFAULT_WORKSPACE),
                      allowed_roots=roots.split(os.pathsep) if roots else None,
                      phone=phone, shared_progress=SharedProgressSettings(config_dir=config_dir()))
