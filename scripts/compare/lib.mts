// Pure logic of the comparison: no file system, process or network access.

import type {
  Category,
  Conversion,
  ConvertedSample,
  Outcome,
  RenderResult,
  Result,
  Side,
  Summary,
  ValidatorError,
} from "./types.mts";

export const CATEGORIES: Record<
  Category,
  { title: string; needsReview: boolean }
> = {
  "status-changed": {
    title: "Conversion outcome changed",
    needsReview: true,
  },
  "visual-changed": {
    title: "Rendered image changed",
    needsReview: true,
  },
  "render-failed": {
    title: "Could not be rendered",
    needsReview: true,
  },
  "visual-same": {
    title: "SVG text changed, rendered image identical",
    needsReview: false,
  },
  "failure-same": {
    title: "Fails in the same way on both sides",
    needsReview: false,
  },
  identical: {
    title: "SVG byte-identical",
    needsReview: false,
  },
};

/**
 * Maps the way a `wmf-cli` process ended to an outcome.
 *
 * wmf-cli exits with 1 for every error it handles. A panic aborts the release
 * build, so it shows up as a signal; builds that unwind exit with 101.
 */
export function outcomeOf({
  code,
  signal,
  timedOut = false,
}: {
  code: number | null;
  signal: string | null;
  timedOut?: boolean;
}): Outcome {
  if (timedOut) return "timeout";
  if (code === 0) return "ok";
  if (code === 1) return "error";
  return signal ? `crash (${signal})` : `crash (exit ${code})`;
}

/** Whether the pair has to be rendered to decide its category. */
export function needsRender({
  base,
  head,
  sameBytes,
}: Pick<ConvertedSample, "base" | "head" | "sameBytes">): boolean {
  return base.outcome === "ok" && head.outcome === "ok" && !sameBytes;
}

export function classify({
  base,
  head,
  sameBytes,
  render,
}: Pick<Result, "base" | "head" | "sameBytes" | "render">): Category {
  if (base.outcome !== head.outcome) return "status-changed";
  if (base.outcome !== "ok") return "failure-same";
  if (sameBytes) return "identical";
  if (!render || "error" in render) return "render-failed";
  // A uniformly scaled viewBox can fill the canvas with the same pixels.
  if (render.baseViewBox !== render.headViewBox) return "visual-changed";
  return render.diffPixels > 0 ? "visual-changed" : "visual-same";
}

/**
 * Groups the messages in the validator's JSON output by `<side>/<key>`.
 *
 * The JVM can print notices ahead of the JSON document.
 */
export function groupValidatorMessages(
  output: string,
): Partial<Record<string, string[]>> {
  const { messages } = JSON.parse(output.slice(output.indexOf("{"))) as {
    messages: { url?: string; message?: string }[];
  };
  const grouped: Partial<Record<string, string[]>> = {};
  for (const { url, message } of messages) {
    const [, file] = /\/work\/(\w+\/\w+)\.svg$/.exec(url ?? "") ?? [];
    if (!file || !message) {
      throw new Error(`message without a known file: ${message}`);
    }
    (grouped[file] ??= []).push(message);
  }
  return grouped;
}

/**
 * Validator messages that only the head side has, as `{ message, count }`.
 *
 * Messages are compared by text and count because line numbers shift whenever
 * the markup changes.
 */
export function newMessages(
  baseMessages: string[],
  headMessages: string[],
): ValidatorError[] {
  const remaining = new Map<string, number>();
  for (const message of baseMessages) {
    remaining.set(message, (remaining.get(message) ?? 0) + 1);
  }

  const added = new Map<string, number>();
  for (const message of headMessages) {
    const left = remaining.get(message) ?? 0;
    if (left > 0) {
      remaining.set(message, left - 1);
    } else {
      added.set(message, (added.get(message) ?? 0) + 1);
    }
  }

  return [...added].map(([message, count]) => ({ message, count }));
}

export function needsReview(
  result: Pick<Result, "category" | "newValidatorErrors">,
): boolean {
  return (
    CATEGORIES[result.category].needsReview ||
    result.newValidatorErrors.length > 0
  );
}

export function summarize(results: Result[]): Summary {
  const counts: Record<Category, number> = {
    "status-changed": 0,
    "visual-changed": 0,
    "render-failed": 0,
    "visual-same": 0,
    "failure-same": 0,
    identical: 0,
  };
  let baseBytes = 0;
  let headBytes = 0;

  for (const result of results) {
    counts[result.category] += 1;
    baseBytes += result.base.bytes;
    headBytes += result.head.bytes;
  }

  return {
    total: results.length,
    counts,
    newValidatorErrors: results.filter((r) => r.newValidatorErrors.length > 0)
      .length,
    needsReview: results.filter(needsReview).length,
    baseBytes,
    headBytes,
  };
}

const HTML_ESCAPES: Record<string, string> = {
  "&": "&amp;",
  "<": "&lt;",
  ">": "&gt;",
  '"': "&quot;",
  "'": "&#39;",
};

export function escapeHtml(value: string): string {
  return value.replace(/[&<>"']/g, (char) => HTML_ESCAPES[char] ?? char);
}

/** The categories in the order in which they are reported. */
export function categoryEntries() {
  return Object.entries(CATEGORIES) as [
    Category,
    (typeof CATEGORIES)[Category],
  ][];
}

function hasImages(render: RenderResult | undefined): boolean {
  return render !== undefined && "images" in render && render.images;
}

function sideHtml(result: Result, side: Side): string {
  const { outcome, bytes, lastLog }: Conversion = result[side];
  const svg =
    outcome === "ok"
      ? `<a href="${side}/${result.key}.svg">SVG</a> (${bytes} bytes), `
      : "";
  const image = hasImages(result.render)
    ? `<img loading="lazy" src="images/${result.key}-${side}.png" alt="">`
    : "";
  const reason = outcome === "ok" ? "" : `<pre>${escapeHtml(lastLog)}</pre>`;

  return `<figure><figcaption>${side}: ${escapeHtml(outcome)}, ${svg}<a href="${side}/${result.key}.log">log</a></figcaption>${image}${reason}</figure>`;
}

function renderNotes(render: RenderResult): string[] {
  if ("error" in render) return [render.error];

  const notes = [];
  if (render.baseViewBox !== render.headViewBox) {
    notes.push(`viewBox: ${render.baseViewBox} -> ${render.headViewBox}`);
  }
  if (render.diffPixels > 0) {
    notes.push(
      `${render.diffPixels} of ${render.width * render.height} pixels differ, largest channel difference ${render.maxDelta}`,
    );
  }
  return notes;
}

function resultHtml(result: Result): string {
  const notes = result.render ? renderNotes(result.render) : [];
  for (const { message, count } of result.newValidatorErrors) {
    notes.push(`new validator error (x${count}): ${message}`);
  }

  const diff = hasImages(result.render)
    ? `<figure><figcaption>difference</figcaption><img loading="lazy" src="images/${result.key}-diff.png" alt=""></figure>`
    : "";

  return `<section><h3>${escapeHtml(result.path)}</h3>
<ul>${notes.map((note) => `<li>${escapeHtml(note)}</li>`).join("")}</ul>
<div class="sides">${sideHtml(result, "base")}${sideHtml(result, "head")}${diff}</div></section>`;
}

export function reportHtml({
  baseLabel,
  headLabel,
  summary,
  results,
}: {
  baseLabel: string;
  headLabel: string;
  summary: Summary;
  results: Result[];
}): string {
  const rows = categoryEntries()
    .map(
      ([category, { title }]) =>
        `<tr><td>${escapeHtml(title)}</td><td>${summary.counts[category]}</td></tr>`,
    )
    .join("\n");

  const groups = categoryEntries()
    .map(([category, { title }]) => ({
      title,
      members: results.filter(
        (result) => result.category === category && needsReview(result),
      ),
    }))
    .filter(({ members }) => members.length > 0)
    .map(
      ({ title, members }) =>
        `<h2>${escapeHtml(title)} (${members.length})</h2>\n${members.map(resultHtml).join("\n")}`,
    )
    .join("\n");

  return `<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>wmf-rs output comparison</title>
<style>
body { font-family: sans-serif; margin: 2rem; }
td { border-bottom: 1px solid #ccc; padding: 0.25rem 1rem 0.25rem 0; }
section { border-top: 1px solid #ccc; }
.sides { display: flex; gap: 1rem; }
figure { flex: 1; margin: 0; min-width: 0; }
img { border: 1px solid #ccc; max-width: 100%; }
pre { white-space: pre-wrap; }
</style>
</head>
<body>
<h1>wmf-rs output comparison</h1>
<p>base: ${escapeHtml(baseLabel)}<br>head: ${escapeHtml(headLabel)}</p>
<table>
<tr><td>Samples</td><td>${summary.total}</td></tr>
${rows}
<tr><td>Samples with new validator errors</td><td>${summary.newValidatorErrors}</td></tr>
<tr><td>Total SVG size</td><td>${summary.baseBytes} -> ${summary.headBytes} bytes</td></tr>
</table>
${groups || "<p>Nothing to review.</p>"}
</body>
</html>
`;
}
