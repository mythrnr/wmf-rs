// Runs inside the browser container: drives headless Chromium over the pairs in
// `<work dir>/pairs.json` and writes `<work dir>/render.json` and the images of
// the pairs that differ.

import { spawn } from "node:child_process";
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { createServer, type IncomingMessage } from "node:http";
import { stripTypeScriptTypes } from "node:module";
import type { AddressInfo } from "node:net";
import { join } from "node:path";

import type { PageResult, Pair, RenderResult } from "./types.mts";

const WORK_DIR = "/work";
const BROWSERS_DIR = "/ms-playwright";
const STALL_TIMEOUT_MS = 60_000;
const SVG_PATH = /^\/work\/(base|head)\/[0-9a-f]+\.svg$/;

const page = readFileSync(new URL("render-page.html", import.meta.url));
const pageScript = stripTypeScriptTypes(
  readFileSync(new URL("render-page.mts", import.meta.url), "utf8"),
);
const queue = JSON.parse(
  readFileSync(join(WORK_DIR, "pairs.json"), "utf8"),
) as Pair[];
const results: Record<string, RenderResult> = {};
let current: Pair | null = null;
let stopBrowser = () => {};
let stallTimer: NodeJS.Timeout | undefined;

function findBrowser(): string {
  const release = readdirSync(BROWSERS_DIR).find((name) =>
    name.startsWith("chromium_headless_shell-"),
  );
  if (!release) throw new Error(`no headless Chromium in ${BROWSERS_DIR}`);

  const platform = readdirSync(join(BROWSERS_DIR, release)).find((name) =>
    name.startsWith("chrome-headless-shell-"),
  );
  if (!platform) throw new Error(`no headless Chromium in ${release}`);
  return join(BROWSERS_DIR, release, platform, "chrome-headless-shell");
}

function record(key: string, result: PageResult): void {
  current = null;
  if ("error" in result) {
    results[key] = result;
    return;
  }

  const { images, ...rendered } = result;
  if (images) {
    for (const [name, url] of Object.entries(images)) {
      writeFileSync(
        join(WORK_DIR, "images", `${key}-${name}.png`),
        Buffer.from(url.slice(url.indexOf(",") + 1), "base64"),
      );
    }
  }
  results[key] = { ...rendered, images: images !== undefined };
}

function restartStallTimer(): void {
  clearTimeout(stallTimer);
  stallTimer = setTimeout(() => stopBrowser(), STALL_TIMEOUT_MS);
}

async function readBody(request: IncomingMessage): Promise<string> {
  const chunks: Buffer[] = [];
  for await (const chunk of request) chunks.push(chunk);
  return Buffer.concat(chunks).toString();
}

const server = createServer(async (request, response) => {
  const { url = "" } = request;

  if (url === "/") {
    response.setHeader("content-type", "text/html");
    response.end(page);
  } else if (url === "/render-page.js") {
    response.setHeader("content-type", "text/javascript");
    response.end(pageScript);
  } else if (url === "/next") {
    restartStallTimer();
    current = queue.shift() ?? null;
    if (current) {
      response.end(JSON.stringify(current));
    } else {
      response.writeHead(204).end();
      stopBrowser();
    }
  } else if (url.startsWith("/result/")) {
    record(
      url.slice("/result/".length),
      JSON.parse(await readBody(request)) as PageResult,
    );
    response.end();
  } else if (SVG_PATH.test(url)) {
    response.setHeader("content-type", "image/svg+xml");
    response.end(readFileSync(url));
  } else {
    response.writeHead(404).end();
  }
});

function runBrowser(executable: string, port: number): Promise<void> {
  return new Promise((resolve, reject) => {
    const browser = spawn(
      executable,
      [
        // The container is the sandbox: it has no network and no privileges.
        "--no-sandbox",
        "--disable-gpu",
        "--force-color-profile=srgb",
        "--remote-debugging-port=0",
        "--user-data-dir=/tmp/profile",
        `http://127.0.0.1:${port}/`,
      ],
      { stdio: "ignore" },
    );
    stopBrowser = () => browser.kill("SIGKILL");
    restartStallTimer();
    browser.on("error", reject);
    browser.on("exit", () => resolve());
  });
}

/** Marks the pair the browser was working on when it died, if there is one. */
function recordInterrupted(): boolean {
  if (!current) return false;
  record(current.key, { error: "the browser crashed or stalled" });
  return true;
}

mkdirSync(join(WORK_DIR, "images"), { recursive: true });
await new Promise<void>((resolve) => {
  server.listen(0, "127.0.0.1", resolve);
});
const { port } = server.address() as AddressInfo;
const executable = findBrowser();

// A sample that crashes or hangs the browser must not take the others with it.
while (queue.length > 0) {
  const before = queue.length;
  await runBrowser(executable, port);
  if (!recordInterrupted() && queue.length === before) {
    throw new Error("the browser did not start");
  }
}

clearTimeout(stallTimer);
server.close();
server.closeAllConnections();
writeFileSync(join(WORK_DIR, "render.json"), JSON.stringify(results));
