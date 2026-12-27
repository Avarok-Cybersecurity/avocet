#!/usr/bin/env python3
"""Serves player.html and compare.py's results on this machine only (bench/youtube/README.md).

  bench/youtube/serve.py <results dir> --port 8741
"""

import argparse, http.server, os, re, sys, urllib.parse

HERE = os.path.dirname(os.path.abspath(__file__))
# The page may embed YouTube's player and read this server; nothing else, so it cannot fetch media.
POLICY = ("default-src 'none'; frame-src https://www.youtube.com; connect-src 'self'; "
          "style-src 'unsafe-inline'; script-src 'unsafe-inline'; base-uri 'none'; form-action 'none'")


def file_for(url, results):
    """The file a request may read: the page, or one result; None for anything else."""
    path = urllib.parse.urlsplit(url).path
    if path == "/":
        return os.path.join(HERE, "player.html")
    m = re.fullmatch(r"/results/([A-Za-z0-9_-]+\.json)", path)
    return os.path.join(results, m.group(1)) if m else None


def handler(results):
    class Handler(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            path = file_for(self.path, results)
            if path is None or not os.path.isfile(path):
                return self.send_error(404)
            with open(path, "rb") as f:
                body = f.read()
            self.send_response(200)
            self.send_header("Content-Type", "application/json" if path.endswith(".json") else "text/html; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Content-Security-Policy", POLICY)
            # The player asks which page embeds it.
            self.send_header("Referrer-Policy", "strict-origin-when-cross-origin")
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(body)

    return Handler


def main():
    p = argparse.ArgumentParser()
    p.add_argument("results")
    p.add_argument("--port", type=int, required=True)
    a = p.parse_args()
    if not os.path.isdir(a.results):
        sys.exit(f"{a.results} is not a directory")
    print(f"http://localhost:{a.port}/?v=<video id>&clip=<source name>")
    http.server.ThreadingHTTPServer(("127.0.0.1", a.port), handler(a.results)).serve_forever()


if __name__ == "__main__":
    main()
