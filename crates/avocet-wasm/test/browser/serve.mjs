// A static server for the browser tests: the package directory at /, the generated test
// data at /data/. Usage: serve.mjs <port> <data-dir>

import { createReadStream, statSync } from "node:fs";
import { createServer } from "node:http";
import { dirname, extname, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const [port, dataDir] = process.argv.slice(2);
if (!port || !dataDir) {
  console.error("usage: serve.mjs <port> <data-dir>");
  process.exit(2);
}
const pkg = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".wasm": "application/wasm",
  ".json": "application/json",
};

/** The file under `root` for `rel`, or null when `rel` leaves `root`. */
function inside(root, rel) {
  const path = resolve(root, `.${sep}${rel}`);
  return path === root || path.startsWith(root + sep) ? path : null;
}

createServer((req, res) => {
  const url = new URL(req.url, "http://localhost");
  const rel = decodeURIComponent(url.pathname);
  const path = rel.startsWith("/data/") ? inside(resolve(dataDir), rel.slice(6)) : inside(pkg, rel);
  const stat = path && statSync(path, { throwIfNoEntry: false });
  if (!stat?.isFile()) {
    res.writeHead(404).end("not found");
    return;
  }
  res.writeHead(200, {
    "content-type": TYPES[extname(path)] ?? "application/octet-stream",
    "content-length": stat.size,
    "cache-control": "no-store",
  });
  createReadStream(path).pipe(res);
}).listen(Number(port), "127.0.0.1", () => console.log(`serving ${pkg} on ${port}`));

