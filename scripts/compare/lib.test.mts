import assert from "node:assert/strict";
import { describe, test } from "node:test";

import {
  classify,
  escapeHtml,
  groupValidatorMessages,
  needsRender,
  needsReview,
  newMessages,
  outcomeOf,
  reportHtml,
  summarize,
} from "./lib.mts";
import type {
  Category,
  Conversion,
  Outcome,
  Rendered,
  Result,
  ValidatorError,
} from "./types.mts";

type Cases<Input, Expected> = [
  name: string,
  input: Input,
  expected: Expected,
][];

const side = (outcome: Outcome, bytes = 0): Conversion => ({
  outcome,
  bytes,
  lastLog: "",
});
const ok = side("ok");
const error = side("error");
const crash = side("crash (SIGABRT)");
const rendered: Rendered = {
  width: 10,
  height: 10,
  baseViewBox: "0 0 10 10",
  headViewBox: "0 0 10 10",
  diffPixels: 0,
  maxDelta: 0,
  images: false,
};

describe("outcomeOf", () => {
  const cases: Cases<Parameters<typeof outcomeOf>[0], Outcome> = [
    ["success", { code: 0, signal: null }, "ok"],
    ["handled error", { code: 1, signal: null }, "error"],
    ["abort", { code: null, signal: "SIGABRT" }, "crash (SIGABRT)"],
    ["unwinding panic", { code: 101, signal: null }, "crash (exit 101)"],
    [
      "timeout wins over the signal that enforced it",
      { code: null, signal: "SIGKILL", timedOut: true },
      "timeout",
    ],
  ];

  for (const [name, input, expected] of cases) {
    test(name, () => assert.equal(outcomeOf(input), expected));
  }
});

describe("needsRender", () => {
  const cases: Cases<Parameters<typeof needsRender>[0], boolean> = [
    ["both converted, different", { base: ok, head: ok, sameBytes: false }, true],
    ["same bytes", { base: ok, head: ok, sameBytes: true }, false],
    ["head failed", { base: ok, head: error, sameBytes: false }, false],
    ["base failed", { base: error, head: ok, sameBytes: false }, false],
    ["both failed", { base: error, head: error, sameBytes: false }, false],
  ];

  for (const [name, input, expected] of cases) {
    test(name, () => assert.equal(needsRender(input), expected));
  }
});

describe("classify", () => {
  const cases: Cases<Parameters<typeof classify>[0], Category> = [
    ["same bytes", { base: ok, head: ok, sameBytes: true }, "identical"],
    ["same pixels", { base: ok, head: ok, sameBytes: false, render: rendered }, "visual-same"],
    [
      "one different pixel",
      { base: ok, head: ok, sameBytes: false, render: { ...rendered, diffPixels: 1 } },
      "visual-changed",
    ],
    [
      "same pixels but different viewBox",
      {
        base: ok,
        head: ok,
        sameBytes: false,
        render: { ...rendered, headViewBox: "0 0 20 20" },
      },
      "visual-changed",
    ],
    [
      "render error",
      { base: ok, head: ok, sameBytes: false, render: { error: "not well-formed" } },
      "render-failed",
    ],
    ["missing render result", { base: ok, head: ok, sameBytes: false }, "render-failed"],
    ["regression to error", { base: ok, head: error, sameBytes: false }, "status-changed"],
    ["crash became error", { base: crash, head: error, sameBytes: false }, "status-changed"],
    ["fixed failure", { base: error, head: ok, sameBytes: false }, "status-changed"],
    ["same error", { base: error, head: error, sameBytes: false }, "failure-same"],
    ["same crash", { base: crash, head: crash, sameBytes: false }, "failure-same"],
  ];

  for (const [name, input, expected] of cases) {
    test(name, () => assert.equal(classify(input), expected));
  }
});

describe("groupValidatorMessages", () => {
  const message = (url: string, text: string) => ({
    type: "error",
    url,
    message: text,
  });
  const output = (...messages: object[]) =>
    JSON.stringify({ version: "1", messages });

  const cases: Cases<string, Record<string, string[]>> = [
    ["no messages", output(), {}],
    [
      "JVM notice before the document",
      `Picked up JAVA_TOOL_OPTIONS: \n${output()}\n`,
      {},
    ],
    [
      "several files and messages",
      output(
        message("file:/work/base/0a.svg", "x"),
        message("file:/work/head/0a.svg", "x"),
        message("file:/work/head/0a.svg", "y"),
      ),
      { "base/0a": ["x"], "head/0a": ["x", "y"] },
    ],
  ];

  for (const [name, input, expected] of cases) {
    test(name, () => assert.deepEqual(groupValidatorMessages(input), expected));
  }

  for (const [name, input] of [
    ["output without JSON", "Unable to find image"],
    ["message without a file", output({ type: "non-document-error" })],
  ]) {
    test(`rejects ${name}`, () =>
      assert.throws(() => groupValidatorMessages(input)));
  }
});

describe("newMessages", () => {
  const cases: Cases<{ base: string[]; head: string[] }, ValidatorError[]> = [
    ["none", { base: [], head: [] }, []],
    ["unchanged", { base: ["a", "b"], head: ["b", "a"] }, []],
    ["fixed", { base: ["a"], head: [] }, []],
    ["added", { base: ["a"], head: ["a", "b"] }, [{ message: "b", count: 1 }]],
    ["repeated more often", { base: ["a"], head: ["a", "a", "a"] }, [{ message: "a", count: 2 }]],
  ];

  for (const [name, input, expected] of cases) {
    test(name, () => assert.deepEqual(newMessages(input.base, input.head), expected));
  }
});

const result = (
  category: Category,
  overrides: Partial<Result> = {},
): Result => ({
  key: "0123456789ab",
  path: "sample.wmf",
  category,
  base: side("ok", 100),
  head: side("ok", 40),
  sameBytes: category === "identical",
  newValidatorErrors: [],
  ...overrides,
});

describe("needsReview", () => {
  const added = [{ message: "Duplicate ID", count: 1 }];

  const cases: Cases<Result, boolean> = [
    ["identical", result("identical"), false],
    ["visual-same", result("visual-same"), false],
    ["failure-same", result("failure-same"), false],
    ["visual-changed", result("visual-changed"), true],
    ["status-changed", result("status-changed"), true],
    ["render-failed", result("render-failed"), true],
    [
      "same image with a new validator error",
      result("visual-same", { newValidatorErrors: added }),
      true,
    ],
  ];

  for (const [name, input, expected] of cases) {
    test(name, () => assert.equal(needsReview(input), expected));
  }
});

test("summarize counts every category and adds up sizes", () => {
  const summary = summarize([
    result("identical"),
    result("identical"),
    result("visual-changed"),
    result("visual-same", {
      newValidatorErrors: [{ message: "Duplicate ID", count: 1 }],
    }),
  ]);

  assert.deepEqual(summary, {
    total: 4,
    counts: {
      "status-changed": 0,
      "visual-changed": 1,
      "render-failed": 0,
      "visual-same": 1,
      "failure-same": 0,
      identical: 2,
    },
    newValidatorErrors: 1,
    needsReview: 2,
    baseBytes: 400,
    headBytes: 160,
  });
});

test("escapeHtml escapes markup", () => {
  assert.equal(
    escapeHtml(`<a href="x">'&'</a>`),
    "&lt;a href=&quot;x&quot;&gt;&#39;&amp;&#39;&lt;/a&gt;",
  );
});

describe("reportHtml", () => {
  const render = (results: Result[]) =>
    reportHtml({
      baseLabel: "master",
      headLabel: "working tree",
      summary: summarize(results),
      results,
    });

  test("lists only the samples to review", () => {
    const html = render([
      result("identical", { path: "same.wmf" }),
      result("visual-changed", { path: "changed.wmf" }),
    ]);

    assert.ok(html.includes("changed.wmf"));
    assert.ok(!html.includes("same.wmf"));
  });

  test("escapes sample paths and logs", () => {
    const html = render([
      result("status-changed", {
        path: "<img src=x>.wmf",
        head: { outcome: "error", bytes: 0, lastLog: "<script>" },
      }),
    ]);

    assert.ok(!html.includes("<img src=x>"));
    assert.ok(!html.includes("<script>"));
  });

  test("says so when there is nothing to review", () => {
    assert.ok(render([result("identical")]).includes("Nothing to review."));
  });
});
