#!/usr/bin/env python3
"""Unit & local HTTP contract tests for tools/closepaw_agy_bridge.py (zero external network)."""
from __future__ import annotations

import http.server
import json
import pathlib
import tempfile
import threading
import unittest
import urllib.error
import urllib.request

import closepaw_agy_bridge as bridge


class _MockUpstreamHandler(http.server.BaseHTTPRequestHandler):
    last_auth: str = ""
    last_payload: dict | None = None

    def log_message(self, fmt, *args):
        return

    def do_POST(self):
        type(self).last_auth = self.headers.get("Authorization", "")
        length = int(self.headers.get("Content-Length", "0"))
        payload = json.loads(self.rfile.read(length).decode("utf-8"))
        type(self).last_payload = payload

        if payload.get("stream"):
            sse = (
                'data: {"id":"cmpl-1","object":"chat.completion.chunk","choices":[{"index":0,"delta":{"content":"hola"},"finish_reason":null}]}\n\n'
                'data: [DONE]\n\n'
            ).encode("utf-8")
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Content-Length", str(len(sse)))
            self.end_headers()
            self.wfile.write(sse)
            return

        resp = {
            "id": "cmpl-test",
            "object": "chat.completion",
            "model": payload["model"],
            "choices": [
                {
                    "index": 0,
                    "message": {"role": "assistant", "content": "antigravity-ok"},
                    "finish_reason": "stop",
                }
            ],
        }
        body = json.dumps(resp).encode("utf-8")
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


class ClosePawAgyBridgeTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.tok_path = pathlib.Path(self.tmp.name) / "oauth.json"
        self.tok_path.write_text(json.dumps({"access_token": "fake-agy-oauth-token-123"}), encoding="utf-8")

        self.upstream = bridge.ThreadingHTTPServer(("127.0.0.1", 0), _MockUpstreamHandler)
        self.up_port = self.upstream.server_address[1]
        threading.Thread(target=self.upstream.serve_forever, daemon=True).start()

        cfg = bridge.BridgeConfig(
            bridge_token="local-bridge-secret-token",
            upstream_base=f"http://127.0.0.1:{self.up_port}",
            oauth_token_path=self.tok_path,
            api_key_override="",
        )
        self.srv = bridge.ThreadingHTTPServer(("127.0.0.1", 0), bridge.make_handler(cfg))
        self.port = self.srv.server_address[1]
        threading.Thread(target=self.srv.serve_forever, daemon=True).start()

    def tearDown(self) -> None:
        self.srv.shutdown()
        self.srv.server_close()
        self.upstream.shutdown()
        self.upstream.server_close()
        self.tmp.cleanup()

    def test_fail_closed_requires_bearer(self) -> None:
        req = urllib.request.Request(f"http://127.0.0.1:{self.port}/v1/models")
        with self.assertRaises(urllib.error.HTTPError) as ctx:
            urllib.request.urlopen(req, timeout=5)
        self.assertEqual(ctx.exception.code, 401)

    def test_models_endpoint(self) -> None:
        req = urllib.request.Request(
            f"http://127.0.0.1:{self.port}/v1/models",
            headers={"Authorization": "Bearer local-bridge-secret-token"},
        )
        with urllib.request.urlopen(req, timeout=5) as resp:
            data = json.loads(resp.read().decode("utf-8"))
        self.assertEqual(data["object"], "list")
        ids = [m["id"] for m in data["data"]]
        self.assertIn("gemini-2.5-pro", ids)

    def test_chat_completions_non_streaming_and_alias_normalization(self) -> None:
        body = json.dumps({
            "model": "antigravity-gemini-2.5-pro",
            "messages": [{"role": "user", "content": "ping"}],
        }).encode("utf-8")
        req = urllib.request.Request(
            f"http://127.0.0.1:{self.port}/v1/chat/completions",
            data=body,
            method="POST",
            headers={
                "Content-Type": "application/json",
                "Authorization": "Bearer local-bridge-secret-token",
            },
        )
        with urllib.request.urlopen(req, timeout=5) as resp:
            data = json.loads(resp.read().decode("utf-8"))
        self.assertEqual(data["choices"][0]["message"]["content"], "antigravity-ok")
        self.assertEqual(_MockUpstreamHandler.last_payload["model"], "gemini-2.5-pro")
        self.assertEqual(_MockUpstreamHandler.last_auth, "Bearer fake-agy-oauth-token-123")

    def test_chat_completions_streaming_sse(self) -> None:
        body = json.dumps({
            "model": "antigravity-gemini-2.5-flash",
            "stream": True,
            "messages": [{"role": "user", "content": "stream"}],
        }).encode("utf-8")
        req = urllib.request.Request(
            f"http://127.0.0.1:{self.port}/v1/chat/completions",
            data=body,
            method="POST",
            headers={
                "Content-Type": "application/json",
                "Authorization": "Bearer local-bridge-secret-token",
            },
        )
        with urllib.request.urlopen(req, timeout=5) as resp:
            raw = resp.read().decode("utf-8")
        self.assertIn('"content":"hola"', raw)
        self.assertIn("data: [DONE]", raw)


if __name__ == "__main__":
    unittest.main()
