"""fetch_clips.body: a broken transfer leaves nothing of itself behind."""

import http.server, os, sys, tempfile, threading, unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fetch_clips  # noqa: E402

DATA = bytes(range(256)) * 40


class Broken(http.server.BaseHTTPRequestHandler):
    """Breaks off its first `failures` answers half way."""

    failures = 0

    def do_GET(self):
        a, b = map(int, self.headers["Range"].removeprefix("bytes=").split("-"))
        part = DATA[a:b + 1]
        self.send_response(206)
        self.send_header("Content-Length", str(len(part)))
        self.end_headers()
        if type(self).failures > 0:
            type(self).failures -= 1
            part = part[:len(part) // 2]
        self.wfile.write(part)

    def log_message(self, *_):
        pass


class Body(unittest.TestCase):
    def run_with(self, failures, tries):
        Broken.failures = failures
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Broken)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        with tempfile.NamedTemporaryFile() as f:
            f.write(b"head\n")
            fetch_clips.body(f"http://127.0.0.1:{server.server_port}/", 100, 5000, f, tries=tries, wait_s=0)
            f.flush()
            with open(f.name, "rb") as g:
                return g.read()

    def test_broken_transfers_are_taken_back(self):
        self.assertEqual(self.run_with(2, 3), b"head\n" + DATA[100:5100])

    def test_gives_up_with_an_error(self):
        with self.assertRaisesRegex(SystemExit, "curl failed 2 times"):
            self.run_with(5, 2)


if __name__ == "__main__":
    unittest.main()
