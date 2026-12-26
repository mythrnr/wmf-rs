// Converts real WMF files with two versions of wmf-cli and reports how the
// resulting SVGs differ. See README.md in this directory.

import { execFileSync, spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  closeSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  openSync,
  readFileSync,
  readdirSync,
  renameSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { availableParallelism } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

import {
  categoryEntries,
  classify,
  groupValidatorMessages,
  needsRender,
  newMessages,
  outcomeOf,
  reportHtml,
  summarize,
} from "./lib.mts";
import type {
  Conversion,
  ConvertedSample,
  RenderResult,
  Result,
  Sample,
  Side,
  Summary,
} from "./types.mts";

interface Build {
  binary: string;
  label: string;
}

const SCRIPT_DIR = fileURLToPath(new URL(".", import.meta.url));
const PROJECT_DIR = resolve(SCRIPT_DIR, "../..");
const CACHE_DIR = join(PROJECT_DIR, "target/compare");
const REPORT_DIR = join(CACHE_DIR, "report");
const BROWSER_IMAGE = "mcr.microsoft.com/playwright:v1.66.0-noble";
const VALIDATOR_IMAGE = "ghcr.io/validator/validator:latest";
const CONVERT_TIMEOUT_MS = 30_000;
const MAX_BUFFER = 1024 ** 3;

const USAGE = `Usage: node scripts/compare/main.mts [options] <WMF file or directory>...

Options:
  --base <ref>     Git ref to compare against (default: master)
  --head <ref>     Git ref to check (default: the working tree)
  --no-validate    Skip the SVG validator
  --help           Show this message`;

function parseCommandLine() {
  const { values, positionals } = parseArgs({
    allowPositionals: true,
    allowNegative: true,
    options: {
      base: { type: "string", default: "master" },
      head: { type: "string" },
      validate: { type: "boolean", default: true },
      help: { type: "boolean", default: false },
    },
  });

  if (values.help) {
    console.log(USAGE);
    process.exit(0);
  }
  if (positionals.length === 0) throw new Error(`no samples given\n\n${USAGE}`);

  return { ...values, inputs: positionals.map((path) => resolve(path)) };
}

function git(...args: string[]): string {
  return execFileSync("git", args, {
    cwd: PROJECT_DIR,
    encoding: "utf8",
    maxBuffer: MAX_BUFFER,
  }).trim();
}

function cargoBuild(sourceDir: string, targetDir: string): string {
  execFileSync(
    "cargo",
    ["build", "--release", "--locked", "--quiet", "--package", "wmf-cli"],
    {
      cwd: sourceDir,
      env: { ...process.env, CARGO_TARGET_DIR: targetDir },
      stdio: "inherit",
    },
  );
  return join(targetDir, "release/wmf-cli");
}

/** Builds wmf-cli at `ref`, or takes the binary built for that commit before. */
function buildRef(ref: string): Build {
  const commit = git("rev-parse", "--verify", `${ref}^{commit}`);
  const label = `${ref} (${commit.slice(0, 12)})`;
  const binary = join(CACHE_DIR, "bin", commit);
  if (existsSync(binary)) return { binary, label };

  const sourceDir = join(CACHE_DIR, "src", commit);
  mkdirSync(sourceDir, { recursive: true });
  // Editor and tool settings are not part of the build, and writing them can
  // be blocked where this runs in a sandbox.
  const archive = execFileSync(
    "git",
    ["archive", commit, ".", ":(exclude).*"],
    { cwd: PROJECT_DIR, maxBuffer: MAX_BUFFER },
  );
  execFileSync("tar", ["-x", "-C", sourceDir], { input: archive });

  // Commits must not share a target directory: the archived files carry the
  // commit time, so cargo takes the artifacts of a previously built commit for
  // up to date and hands out the wrong binary.
  const targetDir = join(CACHE_DIR, "build", commit);
  const built = cargoBuild(sourceDir, targetDir);
  mkdirSync(join(CACHE_DIR, "bin"), { recursive: true });
  copyFileSync(built, `${binary}.tmp`);
  renameSync(`${binary}.tmp`, binary);
  rmSync(targetDir, { recursive: true });
  rmSync(sourceDir, { recursive: true });
  return { binary, label };
}

function buildWorkingTree(): Build {
  const dirty = git("status", "--porcelain") ? ", uncommitted changes" : "";
  return {
    binary: cargoBuild(PROJECT_DIR, join(PROJECT_DIR, "target")),
    label: `working tree (${git("rev-parse", "HEAD").slice(0, 12)}${dirty})`,
  };
}

function* findSamples(path: string): Generator<string> {
  if (!statSync(path).isDirectory()) {
    yield path;
    return;
  }
  for (const entry of readdirSync(path, {
    recursive: true,
    withFileTypes: true,
  })) {
    if (entry.isFile() && /\.wmf$/i.test(entry.name)) {
      yield join(entry.parentPath, entry.name);
    }
  }
}

/** Collects the samples, keeping one path per distinct content. */
function collectSamples(inputs: string[]): Sample[] {
  const samples = new Map<string, Sample>();
  for (const input of inputs) {
    for (const path of findSamples(input)) {
      const key = createHash("sha256")
        .update(readFileSync(path))
        .digest("hex")
        .slice(0, 16);
      if (!samples.has(key)) samples.set(key, { key, path });
    }
  }
  if (samples.size === 0) throw new Error("no WMF files found");
  return [...samples.values()].sort((a, b) => (a.path < b.path ? -1 : 1));
}

function convert(
  binary: string,
  side: Side,
  { key, path }: Sample,
): Promise<Conversion> {
  const output = join(REPORT_DIR, side, `${key}.svg`);
  const logPath = join(REPORT_DIR, side, `${key}.log`);
  const log = openSync(logPath, "w");
  const { RUST_LOG: _, ...env } = process.env;

  return new Promise((resolvePromise, reject) => {
    const child = spawn(binary, ["--input", path, "--output", output], {
      env,
      stdio: ["ignore", log, log],
    });
    closeSync(log);

    let timedOut = false;
    const timer = setTimeout(() => {
      timedOut = true;
      child.kill("SIGKILL");
    }, CONVERT_TIMEOUT_MS);

    child.on("error", reject);
    child.on("exit", (code, signal) => {
      clearTimeout(timer);
      const outcome = outcomeOf({ code, signal, timedOut });
      const converted = outcome === "ok";
      resolvePromise({
        outcome,
        bytes: converted ? statSync(output).size : 0,
        lastLog: converted
          ? ""
          : readFileSync(logPath, "utf8").trim().split("\n").slice(-3).join("\n"),
      });
    });
  });
}

async function convertAll(
  samples: Sample[],
  binaries: Record<Side, string>,
): Promise<ConvertedSample[]> {
  const pending = samples.values();
  const converted: ConvertedSample[] = [];

  const worker = async () => {
    for (const sample of pending) {
      const base = await convert(binaries.base, "base", sample);
      const head = await convert(binaries.head, "head", sample);
      const read = (side: Side) =>
        readFileSync(join(REPORT_DIR, side, `${sample.key}.svg`));
      const sameBytes =
        base.outcome === "ok" &&
        head.outcome === "ok" &&
        read("base").equals(read("head"));
      converted.push({ ...sample, base, head, sameBytes });
    }
  };

  await Promise.all(Array.from({ length: availableParallelism() }, worker));
  return converted.sort((a, b) => (a.path < b.path ? -1 : 1));
}

function docker(args: string[], stdio: "inherit" | "pipe") {
  const uid = process.getuid?.() ?? 1000;
  const gid = process.getgid?.() ?? 1000;
  return spawnSync(
    "docker",
    [
      "run",
      "--rm",
      "--network=none",
      "--cap-drop=ALL",
      "--security-opt=no-new-privileges",
      `--user=${uid}:${gid}`,
      ...args,
    ],
    { encoding: "utf8", maxBuffer: MAX_BUFFER, stdio },
  );
}

function render(keys: string[]): Partial<Record<string, RenderResult>> {
  if (keys.length === 0) return {};

  writeFileSync(
    join(REPORT_DIR, "pairs.json"),
    JSON.stringify(keys.map((key) => ({ key }))),
  );
  const { status, error } = docker(
    [
      "--init",
      "--shm-size=1g",
      "--env=HOME=/tmp",
      `--volume=${SCRIPT_DIR}:/compare:ro`,
      `--volume=${REPORT_DIR}:/work`,
      BROWSER_IMAGE,
      "node",
      // Stripping the types of the page script is still experimental in Node.
      "--disable-warning=ExperimentalWarning",
      "/compare/render.mts",
    ],
    "inherit",
  );
  if (status !== 0) {
    throw new Error("rendering in the browser container failed", {
      cause: error,
    });
  }
  return JSON.parse(readFileSync(join(REPORT_DIR, "render.json"), "utf8"));
}

/** Returns the validator's error messages, keyed by `<side>/<key>`. */
function validate(keys: string[]): Partial<Record<string, string[]>> {
  if (keys.length === 0) return {};

  // The validator exits with 1 when it finds errors, so the status alone does
  // not tell a finding from a failure. Its JSON output goes to stderr.
  const { stderr, error } = docker(
    [
      `--volume=${REPORT_DIR}:/work:ro`,
      VALIDATOR_IMAGE,
      "vnu",
      "--errors-only",
      "--format",
      "json",
      "--svg",
      ...keys.flatMap((key) => [`/work/base/${key}.svg`, `/work/head/${key}.svg`]),
    ],
    "pipe",
  );

  try {
    return groupValidatorMessages(stderr);
  } catch (cause) {
    throw new Error(`the SVG validator failed: ${stderr.slice(0, 2000)}`, {
      cause: error ?? cause,
    });
  }
}

function printSummary(summary: Summary, labels: Record<Side, string>): void {
  console.log(`base: ${labels.base}\nhead: ${labels.head}\n`);
  console.log(`${String(summary.total).padStart(6)}  samples`);
  for (const [category, { title }] of categoryEntries()) {
    console.log(`${String(summary.counts[category]).padStart(6)}  ${title}`);
  }
  console.log(
    `${String(summary.newValidatorErrors).padStart(6)}  With new validator errors`,
  );
  console.log(
    `\nTotal SVG size: ${summary.baseBytes} -> ${summary.headBytes} bytes`,
  );
  console.log(`Report: ${join(REPORT_DIR, "index.html")}`);
}

async function main(): Promise<number> {
  const options = parseCommandLine();
  const samples = collectSamples(options.inputs);

  console.log("Building wmf-cli...");
  const base = buildRef(options.base);
  const head = options.head ? buildRef(options.head) : buildWorkingTree();

  rmSync(REPORT_DIR, { recursive: true, force: true });
  mkdirSync(join(REPORT_DIR, "base"), { recursive: true });
  mkdirSync(join(REPORT_DIR, "head"), { recursive: true });

  console.log(`Converting ${samples.length} samples...`);
  const converted = await convertAll(samples, {
    base: base.binary,
    head: head.binary,
  });

  const changed = converted.filter(needsRender).map(({ key }) => key);
  if (changed.length > 0) {
    console.log(`Comparing ${changed.length} changed SVGs...`);
  }
  const renders = render(changed);
  const messages = options.validate ? validate(changed) : {};

  const results = converted.map((sample): Result => ({
    ...sample,
    render: renders[sample.key],
    category: classify({ ...sample, render: renders[sample.key] }),
    newValidatorErrors: newMessages(
      messages[`base/${sample.key}`] ?? [],
      messages[`head/${sample.key}`] ?? [],
    ),
  }));
  const summary = summarize(results);

  writeFileSync(
    join(REPORT_DIR, "results.json"),
    JSON.stringify({ base: base.label, head: head.label, summary, results }, null, 2),
  );
  writeFileSync(
    join(REPORT_DIR, "index.html"),
    reportHtml({
      baseLabel: base.label,
      headLabel: head.label,
      summary,
      results,
    }),
  );

  console.log("");
  printSummary(summary, { base: base.label, head: head.label });
  return summary.needsReview > 0 ? 1 : 0;
}

// Exit code 1 means "there is something to review", so failures of the tool
// itself use 2.
process.exitCode = await main().catch((error) => {
  console.error(error);
  return 2;
});
