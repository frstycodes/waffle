#!/usr/bin/env python3
"""Serves public/ at http://localhost:4320, never cached."""
import functools
import pathlib
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer


class Fresh(SimpleHTTPRequestHandler):
    def end_headers(self):
        self.send_header("Cache-Control", "no-store")
        super().end_headers()

    def send_error(self, code, message=None, explain=None):
        if code != 404:
            return super().send_error(code, message, explain)
        page = (folder / "404.html").read_bytes()
        self.send_response(404)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(page)))
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(page)


# http.server queues five connections by default and refuses the rest, which breaks a page with this many modules.
ThreadingHTTPServer.request_queue_size = 128
folder = pathlib.Path(__file__).parent / "public"
ThreadingHTTPServer(("127.0.0.1", 4320), functools.partial(Fresh, directory=folder)).serve_forever()
