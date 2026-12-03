"""Serve the RT-950 Pro Remote assets on this computer's loopback interface."""

import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path


APP_ROOT = Path(__file__).resolve().parent
ASSETS = {
    "/": ("index.html", "text/html; charset=utf-8"),
    "/index.html": ("index.html", "text/html; charset=utf-8"),
    "/style.css": ("style.css", "text/css; charset=utf-8"),
    "/app.mjs": ("app.mjs", "text/javascript; charset=utf-8"),
    "/link.mjs": ("link.mjs", "text/javascript; charset=utf-8"),
    "/data.mjs": ("data.mjs", "text/javascript; charset=utf-8"),
    "/demo.mjs": ("demo.mjs", "text/javascript; charset=utf-8"),
    "/audio.mjs": ("audio.mjs", "text/javascript; charset=utf-8"),
    "/icon.svg": ("icon.svg", "image/svg+xml"),
}


class ConsoleHandler(BaseHTTPRequestHandler):
    def do_HEAD(self):
        self.send_asset(body=False)

    def do_GET(self):
        self.send_asset(body=True)

    def send_asset(self, body):
        port = self.server.server_port
        hosts = [f"localhost:{port}", f"127.0.0.1:{port}"]
        if port == 80:
            hosts += ["localhost", "127.0.0.1"]
        host_headers = self.headers.get_all("Host", [])
        if len(host_headers) != 1 or host_headers[0].lower() not in hosts:
            self.send_error(400, "Use the loopback address")
            return

        asset = ASSETS.get(self.path.partition("?")[0])
        if asset is None:
            self.send_error(404)
            return

        name, content_type = asset
        path = APP_ROOT / name
        try:
            if path.resolve(strict=True) != path:
                self.send_error(404)
                return
            content = path.read_bytes()
        except (OSError, RuntimeError):
            self.send_error(404)
            return

        self.send_response(200)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(content)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Cross-Origin-Resource-Policy", "same-origin")
        self.send_header("Content-Security-Policy", "default-src 'self'; object-src 'none'; "
                         "img-src 'self' blob: data:; base-uri 'none'; frame-ancestors 'none'")
        self.end_headers()
        if body:
            self.wfile.write(content)

    def log_message(self, *_):
        pass


class ConsoleServer(ThreadingHTTPServer):
    allow_reuse_address = False


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8765)
    args = parser.parse_args()
    if not 1 <= args.port <= 65535:
        parser.error("port must be between 1 and 65535")
    try:
        server = ConsoleServer(("127.0.0.1", args.port), ConsoleHandler)
    except OSError as error:
        parser.exit(1, f"Could not listen on port {args.port}. {error}\n")
    with server:
        print(f"Open http://localhost:{args.port}/ in Chrome. Press Ctrl+C to stop.", flush=True)
        try:
            server.serve_forever(poll_interval=0.25)
        except KeyboardInterrupt:
            pass


if __name__ == "__main__":
    main()
