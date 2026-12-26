// Runs in the browser: takes pairs from the server in render.mts, draws both
// SVGs and sends back how their pixels differ. Node only strips the types when
// it serves this file, so everything but types has to be defined here.

import type { PageResult, Pair } from "./types.mts";

interface Size {
  width: number;
  height: number;
}

const LONGEST_SIDE = 1024;

async function load(path: string) {
  const text = await (await fetch(path)).text();
  const parsed = new DOMParser().parseFromString(text, "image/svg+xml");
  // cspell:ignore parsererror
  if (parsed.querySelector("parsererror")) {
    throw new Error(`${path} is not well-formed`);
  }

  const image = new Image();
  await new Promise((resolve, reject) => {
    image.onload = resolve;
    image.onerror = () => reject(new Error(`${path} could not be loaded`));
    image.src = path;
  });

  return { image, viewBox: parsed.documentElement.getAttribute("viewBox") };
}

function canvasSize(viewBox: string | null): Size {
  const [, , width = 0, height = 0] = (viewBox ?? "")
    .split(/[\s,]+/)
    .map(Number);
  if (!(width > 0 && height > 0)) {
    return { width: LONGEST_SIDE, height: LONGEST_SIDE };
  }

  const scale = LONGEST_SIDE / Math.max(width, height);
  return {
    width: Math.max(1, Math.round(width * scale)),
    height: Math.max(1, Math.round(height * scale)),
  };
}

function createCanvas({ width, height }: Size) {
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  // Keeps the canvas on the CPU, where the result does not depend on a GPU.
  const context = canvas.getContext("2d", { willReadFrequently: true });
  if (!context) throw new Error("no 2D canvas context");
  context.fillStyle = "white";
  context.fillRect(0, 0, width, height);
  return { canvas, context };
}

function draw(image: HTMLImageElement, size: Size) {
  const { canvas, context } = createCanvas(size);
  context.drawImage(image, 0, 0, size.width, size.height);
  return {
    canvas,
    pixels: context.getImageData(0, 0, size.width, size.height).data,
  };
}

function difference(
  base: Uint8ClampedArray,
  head: Uint8ClampedArray,
  size: Size,
) {
  const { canvas, context } = createCanvas(size);
  const output = context.getImageData(0, 0, size.width, size.height);
  let diffPixels = 0;
  let maxDelta = 0;

  for (let i = 0; i < base.length; i += 4) {
    const delta = Math.max(
      Math.abs(base[i] - head[i]),
      Math.abs(base[i + 1] - head[i + 1]),
      Math.abs(base[i + 2] - head[i + 2]),
    );

    if (delta > 0) {
      diffPixels += 1;
      maxDelta = Math.max(maxDelta, delta);
      output.data.set([255, 0, 0, 255], i);
    } else {
      const gray = 192 + (base[i] + base[i + 1] + base[i + 2]) / 12;
      output.data.set([gray, gray, gray, 255], i);
    }
  }

  context.putImageData(output, 0, 0);
  return { canvas, diffPixels, maxDelta };
}

async function compare({ key }: Pair): Promise<PageResult> {
  const base = await load(`/work/base/${key}.svg`);
  const head = await load(`/work/head/${key}.svg`);
  const size = canvasSize(base.viewBox);
  const baseDrawn = draw(base.image, size);
  const headDrawn = draw(head.image, size);
  const diff = difference(baseDrawn.pixels, headDrawn.pixels, size);
  const result = {
    ...size,
    baseViewBox: base.viewBox,
    headViewBox: head.viewBox,
    diffPixels: diff.diffPixels,
    maxDelta: diff.maxDelta,
  };

  if (diff.diffPixels === 0 && base.viewBox === head.viewBox) return result;

  return {
    ...result,
    images: {
      base: baseDrawn.canvas.toDataURL(),
      head: headDrawn.canvas.toDataURL(),
      diff: diff.canvas.toDataURL(),
    },
  };
}

while (true) {
  const response = await fetch("/next", { method: "POST" });
  if (response.status === 204) break;

  const pair = (await response.json()) as Pair;
  const result = await compare(pair).catch(
    (error: unknown): PageResult => ({
      error: error instanceof Error ? error.message : String(error),
    }),
  );

  await fetch(`/result/${pair.key}`, {
    method: "POST",
    body: JSON.stringify(result),
  });
}
