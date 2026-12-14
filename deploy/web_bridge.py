#!/data/data/com.termux/files/usr/bin/python3
# -*- coding: utf-8 -*-
"""Local cockpit bridge (127.0.0.1 ONLY) for the Samsung phone.

Why it exists
-------------
The binary deployed before v13.4 (e.g., v13.1) starts the cockpit
only on 127.0.0.1:9090 and its API key gate responds with 401 JSON to '/' and
'/api/*' because Chrome cannot send the X-API-Key / Authorization headers.
The user saw ERR_CONNECTION_REFUSED on 3000/8080/8090 and,
if they opened 9090 directly, an error JSON instead of the UI.

This proxy listens on the ports the user has tried
(3000/3030/8090/8080), forwards to the real cockpit (9090), and injects the
headers that the browser cannot set:

  * X-API-Key          -> state/megadaemon_api.key  (from the device itself)
  * X-Seere-Auth-Token -> state/cockpit_token       (from the device itself)

It is LOCAL and TEMPORARY: once the new binary is deployed (cockpit with
port aliases and '/' exempt from the gate), this proxy can simply be deleted.

Usage
-----
    python3 deploy/web_bridge.py

Optional environment variables:
    MEGADAEMON_COCKPIT_PORT  real cockpit port (default 9090)
    MEGADAEMON_BRIDGE_PORTS  alias ports (default 3000,3030,8090,8080)
"""
import errno
import http.client
import http.server
import ipaddress
import os
import re
import socket
import socketserver
import sys
import threading
import time
import urllib.error
import urllib.request

BASE = "/data/local/tmp/megadaemon"
ENV = os.path.join(BASE, "megadaemon.env")
STATE_DIRS = (os.path.join(BASE, "state"),
              "<STATE_DIR>")


def _read_file(path):
    try:
        with open(path) as f:
            v = f.read().strip()
        return v
    except Exception:
        return ""


def _from_env(name):
    try:
        with open(ENV) as f:
            m = re.search(r"^%s\s*=\s*(.+)$" % name, f.read(), re.M)
            if m:
                return m.group(1).strip().strip('"').strip("'")
    except Exception:
        pass
    return ""


def read_key():
    """Real daemon API key (mdaemon_sk_live_...).

    v14: applies the SAME validity criterion as the daemon (>= 16 chars).
    Previously the bridge picked the first key it found, even a 5-character
    garbage value from env => the daemon rejected it with 403 and the :80/:8080
    URLs were dead while :3000 worked. Now: env (if valid) -> state file (if valid).
    """
    v = _from_env("MEGADAEMON_API_KEY")
    if len(v) >= 16:
        return v
    for d in STATE_DIRS:
        v = _read_file(os.path.join(d, "megadaemon_api.key"))
        if len(v) >= 16:
            return v
    return ""


def read_cockpit_token():
    """Cockpit write token (X-Seere-Auth-Token)."""
    v = _from_env("SEERE_AUTH_TOKEN") or _from_env("MEGADAEMON_COCKPIT_TOKEN")
    if v:
        return v
    for d in STATE_DIRS:
        v = _read_file(os.path.join(d, "cockpit_token"))
        if v:
            return v
    return ""


def read_port():
    v = os.environ.get("MEGADAEMON_COCKPIT_PORT") or _from_env("MEGADAEMON_COCKPIT_PORT")
    try:
        return int(v)
    except Exception:
        return 9090


def read_ports():
    raw = os.environ.get("MEGADAEMON_BRIDGE_PORTS")
    if not raw:
        raw = "3000,3030,8090,8080,80"
    out = []
    for p in raw.split(","):
        p = p.strip()
        # Privileged ports (80) are allowed: the bridge runs as root and the
        # user types "localhost" without a port. Discard 0.
        if p.isdigit() and 0 < int(p) < 65536:
            out.append(int(p))
    return out or [3000, 3030, 8090, 8080, 80]


KEY = read_key()
COCKPIT_TOKEN = read_cockpit_token()
TARGET = "http://127.0.0.1:%d" % read_port()
PORTS = read_ports()

# --- Dedicated source IP to talk to the cockpit ----------------------------
# The daemon enforces a rate limit of 60 req/min PER IP. On the phone ALL
# traffic exits via 127.0.0.1: the browser, the Cloudflare tunnel, and
# agent calls. With a shared bucket, a UI reload (20+ requests at once)
# starves the tunnel: agents start receiving 429 and the instance "looks down".
# Here the bridge exits with source IP 127.0.0.2 -> Chrome UI has its own
# bucket and the tunnel keeps its own (127.0.0.1).
SRC_IP = os.environ.get("MEGADAEMON_BRIDGE_SRC_IP", "127.0.0.2").strip()
TARGET_HOST = "127.0.0.1"
TARGET_PORT = read_port()


class _BoundHTTPConnection(http.client.HTTPConnection):
    """HTTPConnection that binds the source IP (bind before connect)."""

    def __init__(self, host, port, src_ip=None, timeout=60):
        http.client.HTTPConnection.__init__(self, host, port, timeout=timeout)
        self.src_ip = src_ip

    def connect(self):
        s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        s.settimeout(self.timeout)
        if self.src_ip:
            try:
                s.bind((self.src_ip, 0))
            except OSError:
                s.close()
                self.src_ip = None
        s.connect((self.host, self.port))
        self.sock = s


def _forward(method, path, headers, body):
    """Forwards the request to the real cockpit: (status_code, content_type, body)."""
    conn = _BoundHTTPConnection(TARGET_HOST, TARGET_PORT, SRC_IP, timeout=60)
    try:
        conn.request(method, path, body=body, headers=headers)
        resp = conn.getresponse()
        data = resp.read()
        return resp.status, resp.getheader("Content-Type", "application/octet-stream"), data
    finally:
        try:
            conn.close()
        except Exception:
            pass
HOP_BY_HOP = ("host", "content-length", "connection", "accept-encoding",
              "keep-alive", "proxy-authenticate", "proxy-authorization",
              "te", "trailers", "transfer-encoding", "upgrade")


def allowed_origin(headers):
    """RESTRICTED CORS: only reflects Origin if its host == Host or is in
    MEGADAEMON_ALLOWED_ORIGINS. Never '*' (same criterion as
    cockpit_server.rs::cors_allowed). With '*', any web page on the phone
    could read the page (and its token) and then POST /api/chat -> RCE."""
    origin = (headers.get("Origin") or "").strip()
    if not origin:
        return ""
    host = (headers.get("Host") or "").strip().lower()
    ohost = origin.split("://", 1)[-1].split("/")[0].lower()
    allowed = [x.strip() for x in (os.environ.get("MEGADAEMON_ALLOWED_ORIGINS") or "").split(",") if x.strip()]
    if host and ohost == host:
        return origin
    if origin in allowed:
        return origin
    return ""

def _is_loopback(addr):
    """Is the client address local (127.0.0.0/8 or ::1)?"""
    try:
        return ipaddress.ip_address(str(addr)).is_loopback
    except ValueError:
        return False


def should_inject(client_addr):
    """Only the device itself may receive the API key and root token.

    BEFORE (P0 A-15): it injected whenever the request had NO `Origin` header,
    and the bridge listened on 0.0.0.0 => anyone on Wi-Fi could steal the
    phone's API key and write (root) token. `Origin` and `Host` can be spoofed;
    the peer address cannot.
    """
    return _is_loopback(client_addr)


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    server_version = "md-web-bridge/2"

    def _proxy(self):
        n = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(n) if n else None
        fwd = {}
        for k, v in self.headers.items():
            if k.lower() in HOP_BY_HOP:
                continue
            fwd[k] = v
        # Headers that the browser cannot send. ONLY injected if the client is
        # the device itself (loopback peer): on the phone's network the bridge
        # must not give away the API key or root token (A-15).
        if should_inject(self.client_address[0]):
            # The session token ROTATES on every daemon restart => the value
            # read when the bridge started becomes EXPIRED. Measured on
            # 2026-11-20: the daemon's local provider goes through this same
            # bridge (127.0.0.1:8080 -> 9090) and died with 403 "missing
            # X-Seere-Auth-Token header". They are re-read on every request
            # (64-byte files: zero cost) so the bridge never carries a
            # self-expiring credential.
            key = read_key()
            tok = read_cockpit_token()
            if key and not self.headers.get("X-API-Key"):
                fwd["X-API-Key"] = key
            if tok and not self.headers.get("X-Seere-Auth-Token"):
                fwd["X-Seere-Auth-Token"] = tok
        try:
            code, ct, data = _forward(self.command, self.path, fwd, body)
        except Exception as e:
            data = ('{"error":"bridge","hint":"%s"}' % e).encode()
            code, ct = 502, "application/json"
        self.send_response(code)
        self.send_header("Content-Type", ct)
        self.send_header("Content-Length", str(len(data)))
        origin = allowed_origin(self.headers).replace("\r", "").replace("\n", "")
        self.send_header("Access-Control-Allow-Origin", origin)
        self.send_header("Access-Control-Allow-Headers",
                         "Content-Type, X-Seere-Auth-Token, X-API-Key, Authorization")
        self.send_header("Access-Control-Allow-Methods",
                         "GET, POST, PUT, DELETE, OPTIONS")
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(data)

    do_GET = do_POST = do_PUT = do_DELETE = do_OPTIONS = do_HEAD = _proxy

    def log_message(self, *a):
        pass


class Server(socketserver.ThreadingTCPServer):
    allow_reuse_address = True
    daemon_threads = True


class Server6(Server):
    """Same as Server but on IPv6 (for ::1)."""
    address_family = socket.AF_INET6


def _serve(bind, port):
    """Serves a port and, if bind fails, RETRIES every 5 s.

    Previously, a single bind failure (port busy at startup) killed that thread
    forever: the process stayed alive, the supervisor saw the process and did
    not relaunch anything, and the user saw ERR_CONNECTION_REFUSED on that port
    with no clue in the log.

    With the v13.4+ binary, the daemon ITSELF already serves the alias ports
    (3000/3030/8090/9090) and the bridge cannot bind them (EADDRINUSE). That is
    not a failure: the bridge YIELDS the port to whoever owns it and does not
    retry (retrying every 5 s on a phone tight on RAM is exactly what we do not
    want). All other errors are retried.
    """
    cls = Server6 if ":" in bind else Server
    while True:
        try:
            srv = cls((bind, port), Handler)
        except OSError as e:
            if e.errno == errno.EADDRINUSE:
                print("md-web-bridge: %s:%d ya lo sirve otro proceso; el puente lo cede"
                      % (bind, port))
                sys.stdout.flush()
                return
            print("md-web-bridge: no se pudo escuchar en %s:%d (%s); reintento en 5 s"
                  % (bind, port, e))
            sys.stdout.flush()
            time.sleep(5)
            continue
        try:
            srv.serve_forever()
        except Exception as e:  # pragma: no cover - defensive
            print("md-web-bridge: fallo sirviendo %s:%d (%s); reintento en 5 s"
                  % (bind, port, e))
            sys.stdout.flush()
            time.sleep(5)


def main():
    # Loopback ONLY by default: the bridge gives away the API key and root token,
    # so it must not be exposed to the network. To expose it (only with your own
    # firewall) you must explicitly request it via MD_WEB_BIND.
    binds = [os.environ.get("MD_WEB_BIND", "127.0.0.1")]
    # In addition to IPv4, listen on ::1: Chrome on Android resolves
    # "localhost" to ::1 and responds with ERR_CONNECTION_REFUSED if the server is
    # IPv4-only (the user saw it as "the web UI doesn't work").
    if os.environ.get("MD_WEB_BIND_V6", "1") != "0":
        binds.append("::1")
    for p in PORTS:
        for b in binds:
            threading.Thread(target=_serve, args=(b, p), daemon=True).start()
    print("md-web-bridge: %s -> %s (api_key=%s cockpit_token=%s) bind=%s"
          % (PORTS, TARGET, "si" if KEY else "no", "si" if COCKPIT_TOKEN else "no",
             ",".join(binds)))
    sys.stdout.flush()
    while True:
        threading.Event().wait(3600)


if __name__ == "__main__":
    main()
