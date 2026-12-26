export type Side = "base" | "head";

export type Category =
  | "status-changed"
  | "visual-changed"
  | "render-failed"
  | "visual-same"
  | "failure-same"
  | "identical";

export type Outcome = "ok" | "error" | "timeout" | `crash (${string})`;

export interface Conversion {
  outcome: Outcome;
  bytes: number;
  /** The end of the log, empty when the conversion succeeded. */
  lastLog: string;
}

export interface Rendered {
  width: number;
  height: number;
  baseViewBox: string | null;
  headViewBox: string | null;
  diffPixels: number;
  maxDelta: number;
  /** Whether the images of this pair were written. */
  images: boolean;
}

export interface RenderFailure {
  error: string;
}

export type RenderResult = Rendered | RenderFailure;

/** What the page sends back: the images as data URLs, if there are any. */
export type PageResult =
  | (Omit<Rendered, "images"> & { images?: Record<Side | "diff", string> })
  | RenderFailure;

export interface Pair {
  key: string;
}

export interface Sample extends Pair {
  path: string;
}

export interface ConvertedSample extends Sample {
  base: Conversion;
  head: Conversion;
  sameBytes: boolean;
}

export interface ValidatorError {
  message: string;
  count: number;
}

export interface Result extends ConvertedSample {
  render?: RenderResult | undefined;
  category: Category;
  newValidatorErrors: ValidatorError[];
}

export interface Summary {
  total: number;
  counts: Record<Category, number>;
  newValidatorErrors: number;
  needsReview: number;
  baseBytes: number;
  headBytes: number;
}
