#!/usr/bin/env python3
"""Serves the exam pages and writes down how each one looks now: server.py <folder for the states>"""
import http.server, os, sys

out, here = sys.argv[1], os.path.join(os.path.dirname(os.path.abspath(__file__)), "pages")


class Page(http.server.SimpleHTTPRequestHandler):
    def __init__(self, *a):
        super().__init__(*a, directory=here)

    def do_POST(self):
        body = self.rfile.read(int(self.headers["content-length"]))
        with open(os.path.join(out, os.path.basename(self.path) + ".json"), "wb") as f:
            f.write(body)
        self.send_response(204)
        self.end_headers()

    def log_message(self, *_):
        pass


http.server.ThreadingHTTPServer(("127.0.0.1", 8123), Page).serve_forever()
