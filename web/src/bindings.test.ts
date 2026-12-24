/** types.ts is written by hand and also covers analyses made by earlier versions; what the
 *  Rust side sends has to fit in it. The checks are the assignments: `npm run typecheck`
 *  and `npm run build` fail when they do not hold. */

import { expect, it } from "vitest";

import type * as bindings from "./bindings";
import type * as types from "./types";

const analysis = (sent: bindings.Analysis): types.Analysis => sent;
const status = (sent: bindings.JobStatus): types.JobStatus => sent;
const options = (sent: bindings.AnalysisOptions): Partial<types.JobOptions> => sent;

it("what the application sends fits the interface's types", () => {
  expect([analysis, status, options]).toHaveLength(3);
});
