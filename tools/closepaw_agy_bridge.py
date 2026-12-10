#!/usr/bin/env python3
"""closepaw_agy_bridge.py — OpenAI-compatible local bridge for ClosePaw <-> Antigravity/Gemini.

Exposes:
  - GET  /v1/models
  - POST /v1/chat/completions  (non-streaming JSON and SSE `stream: true`)

Security invariants:
  - Binds strictly to 127.0.0.1 (default port 45160; never uses reserved AGY ports 45157/45158).
  - Fail-closed Bearer token authentication (`CLOSEPAW_AGY_BRIDGE_TOKEN`).
  - Never logs tokens, API keys, or Authorization headers.
  - Supports upstream Google Gemini OpenAI-compatible endpoint using either
    `GEMINI_API_KEY` or an authenticated Antigravity OAuth token file
    (`~/.gemini/jetski-standalone-oauth-token`, field `access_token`).
"""
from __future__ import annotations

import argparse
import hmac
import http.server
import json
import os
import pathlib
import socketserver
import sys
import time
import urllib.error
import urllib.request
from typing import Any

DEFAULT_HOST = "127.0.0.1"
DEFAULT_PORT = 45160
RESERVED_PORTS = frozenset({45157, 45158})
DEFAULT_UPSTREAM_BASE = "https://generativelanguage.googleapis.com/v1beta/openai"
DEFAULT_TOKEN_PATH = pathlib.Path.home() / ".gemini" / "jetski-standalone-oauth-token"

CATALOG_MODELS: list[dict[str, Any]] = [
    {"id": "gemini-2.5-pro", "object": "model", "owned_by": "antigravity-google"},
    {"id": "gemini-2.5-flash", "object": "model", "owned_by": "antigravity-google"},
    {"id": "gemini-2.5-flash-lite", "object": "model", "owned_by": "antigravity-google"},
]


def load_upstream_auth(
    api_key_env: str | None = None,
    oauth_token_path: pathlib.Path = DEFAULT_TOKEN_PATH,
) -> tuple[str, str]:
    """Resolve upstream credential without logging secrets.

    Returns (credential_value, source_kind).
    """
    api_key = (api_key_env if api_key_env is not None else os.environ.get("GEMINI_API_KEY", "")).strip()
    if api_key:
        return api_key, "gemini_api_key"

    if oauth_token_path.is_file():
        with oauth_token_path.open("r", encoding="utf-8") as fh:
            data = json.load(fh)
        tok = str(data.get("access_token") or data.get("token") or "").strip()
        if tok:
            return tok, "antigravity_oauth"

    raise RuntimeError(
        "No upstream credential available (set GEMINI_API_KEY or login to Antigravity OAuth)."
    )


def normalize_model_id(model: str) -> str:
    """Map ClosePaw/Antigravity alias names to upstream Gemini model IDs."""
    m = (model or "").strip()
    if m.startswith("antigravity-"):
        m = m[len("antigravity-"):]
    return m or "gemini-2.5-flash"


def sanitize_chat_request(payload: dict[str, Any]) -> dict[str, Any]:
    """Normalize an incoming OpenAI Chat Completions request for Gemini OpenAI compat."""
    out = dict(payload)
    out["model"] = normalize_model_id(str(payload.get("model", "")))
    # Gemini OpenAI endpoint uses max_tokens / max_completion_tokens cleanly
    if "messages" not in out or not isinstance(out["messages"], list):
        raise ValueError("Request JSON must contain a 'messages' list")
    return out


class BridgeConfig:
    def __init__(
        self,
        bridge_token: str,
        upstream_base: str = DEFAULT_UPSTREAM_BASE,
        oauth_token_path: pathlib.Path = DEFAULT_TOKEN_PATH,
        api_key_override: str | None = None,
        timeout_seconds: float = 120.0,
    ) -> None:
        if not bridge_token or len(bridge_token) < 8:
            raise ValueError("CLOSEPAW_AGY_BRIDGE_TOKEN must be at least 8 characters (fail-closed)")
        self.bridge_token = bridge_token
        self.upstream_base = upstream_base.rstrip("/")
        self.oauth_token_path = oauth_token_path
        self.api_key_override = api_key_override
        self.timeout_seconds = timeout_seconds


def make_handler(cfg: BridgeConfig):
    class Handler(http.server.BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def log_message(self, fmt: str, *args: Any) -> None:
            # Structured, secret-free access log
            ts = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
            sys.stderr.write(f"[closepaw-agy-bridge {ts}] {self.command} {self.path}\n")

        def _send_json(self, code: int, obj: Any) -> None:
            body = json.dumps(obj).encode("utf-8")
            self.send_response(code)
            self.send_header("Content-Type", "application/json; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Connection", "close")
            self.end_headers()
            self.wfile.write(body)

        def _check_auth(self) -> bool:
            hdr = self.headers.get("Authorization", "")
            if not hdr.startswith("Bearer "):
                self._send_json(401, {"error": {"message": "Missing Bearer token", "type": "auth_error"}})
                return False
            supplied = hdr[len("Bearer "):].strip()
            if not hmac.compare_digest(supplied, cfg.bridge_token):
                self._send_json(403, {"error": {"message": "Invalid Bearer token", "type": "auth_error"}})
                return False
            return True

        def do_GET(self) -> None:
            if self.path == "/health":
                self._send_json(200, {"status": "ok", "bridge": "closepaw-antigravity"})
                return
            if not self._check_auth():
                return
            if self.path in ("/v1/models", "/models"):
                self._send_json(200, {"object": "list", "data": CATALOG_MODELS})
                return
            self._send_json(404, {"error": {"message": "Not found", "type": "invalid_request_error"}})

        def do_POST(self) -> None:
            if not self._check_auth():
                return
            if self.path not in ("/v1/chat/completions", "/chat/completions"):
                self._send_json(404, {"error": {"message": "Not found", "type": "invalid_request_error"}})
                return

            try:
                length = int(self.headers.get("Content-Length", "0"))
                if length <= 0 or length > 20 * 1024 * 1024:
                    self._send_json(400, {"error": {"message": "Invalid Content-Length", "type": "invalid_request_error"}})
                    return
                raw = self.rfile.read(length)
                req_json = sanitize_chat_request(json.loads(raw.decode("utf-8")))
            except Exception as exc:
                self._send_json(400, {"error": {"message": f"Bad request: {exc}", "type": "invalid_request_error"}})
                return

            try:
                cred, _kind = load_upstream_auth(
                    api_key_env=cfg.api_key_override,
                    oauth_token_path=cfg.oauth_token_path,
                )
            except Exception as exc:
                self._send_json(503, {"error": {"message": str(exc), "type": "auth_error"}})
                return

            upstream_url = f"{cfg.upstream_base}/chat/completions"
            encoded = json.dumps(req_json).encode("utf-8")
            up_req = urllib.request.Request(
                upstream_url,
                data=encoded,
                method="POST",
                headers={
                    "Content-Type": "application/json",
                    "Authorization": f"Bearer {cred}",
                    "Accept": "text/event-stream" if req_json.get("stream") else "application/json",
                },
            )
            try:
                with urllib.request.urlopen(up_req, timeout=cfg.timeout_seconds) as resp:
                    ctype = resp.headers.get("Content-Type", "application/json")
                    if req_json.get("stream"):
                        self.send_response(resp.status)
                        self.send_header("Content-Type", ctype)
                        self.send_header("Cache-Control", "no-cache")
                        self.send_header("Connection", "close")
                        self.end_headers()
                        while True:
                            chunk = resp.read(4096)
                            if not chunk:
                                break
                            self.wfile.write(chunk)
                            self.wfile.flush()
                    else:
                        body = resp.read()
                        self.send_response(resp.status)
                        self.send_header("Content-Type", ctype)
                        self.send_header("Content-Length", str(len(body)))
                        self.send_header("Connection", "close")
                        self.end_headers()
                        self.wfile.write(body)
            except urllib.error.HTTPError as he:
                err_body = he.read()
                self.send_response(he.code)
                self.send_header("Content-Type", he.headers.get("Content-Type", "application/json"))
                self.send_header("Content-Length", str(len(err_body)))
                self.send_header("Connection", "close")
                self.end_headers()
                self.wfile.write(err_body)
            except Exception as exc:
                self._send_json(502, {"error": {"message": f"Upstream error: {exc}", "type": "api_error"}})

    return Handler


class ThreadingHTTPServer(socketserver.ThreadingMixIn, http.server.HTTPServer):
    daemon_threads = True
    allow_reuse_address = True


def main() -> int:
    parser = argparse.ArgumentParser(description="ClosePaw <-> Antigravity OpenAI-compatible local bridge")
    parser.add_argument("--host", default=DEFAULT_HOST)
    parser.add_argument("--port", type=int, default=DEFAULT_PORT)
    parser.add_argument("--upstream-base", default=os.environ.get("AGY_UPSTREAM_BASE", DEFAULT_UPSTREAM_BASE))
    parser.add_argument("--token-file", default=str(DEFAULT_TOKEN_PATH))
    args = parser.parse_args()

    if args.host not in ("127.0.0.1", "localhost"):
        raise SystemExit("Refusing to bind non-loopback host for security")
    if args.port in RESERVED_PORTS:
        raise SystemExit(f"Port {args.port} is reserved for Antigravity core")

    bridge_token = os.environ.get("CLOSEPAW_AGY_BRIDGE_TOKEN", "").strip()
    cfg = BridgeConfig(
        bridge_token=bridge_token,
        upstream_base=args.upstream_base,
        oauth_token_path=pathlib.Path(args.token_file),
    )
    server = ThreadingHTTPServer((args.host, args.port), make_handler(cfg))
    sys.stderr.write(f"[closepaw-agy-bridge] listening on http://{args.host}:{args.port}/v1\n")
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        server.server_close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
