// Chromium and WebKit, against the package served over HTTP. The parity data (each case's
// frames and the CLI's stream) are written by global-setup.mjs into a temporary directory,
// which global teardown removes.

import { defineConfig, devices } from "@playwright/test";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

/** The port the static server listens on (fixed so the URL is known before it starts). */
const PORT = 4791;
process.env.AVOCET_WASM_TEST_DATA ??= mkdtempSync(join(tmpdir(), "avocet-wasm-browser-"));

export default defineConfig({
  testDir: ".",
  testMatch: "*.spec.mjs",
  globalSetup: "./global-setup.mjs",
  workers: 2,
  timeout: 120_000,
  reporter: "list",
  use: { baseURL: `http://127.0.0.1:${PORT}` },
  projects: [
    { name: "chromium", use: { ...devices["Desktop Chrome"] } },
    { name: "webkit", use: { ...devices["Desktop Safari"] } },
  ],
  webServer: {
    command: `node test/browser/serve.mjs ${PORT} ${process.env.AVOCET_WASM_TEST_DATA}`,
    cwd: join(import.meta.dirname, "../.."),
    url: `http://127.0.0.1:${PORT}/test/browser/page.html`,
    reuseExistingServer: false,
  },
});
