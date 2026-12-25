// node --test "tools/licenses/*.test.mjs"

import assert from "node:assert/strict";
import { test } from "node:test";

import { chosen } from "./spdx.mjs";

test("a choice needs one compatible license, and a sum needs them all", () => {
  assert.deepEqual(chosen("MIT"), ["MIT"]);
  assert.deepEqual(chosen("GPL-2.0-only OR MIT"), ["MIT"]);
  assert.deepEqual(chosen("MIT/Apache-2.0"), ["MIT"]);
  assert.deepEqual(chosen("ISC AND (Apache-2.0 OR ISC) AND OpenSSL"), null);
  assert.deepEqual(chosen("ISC AND (OpenSSL OR BSD-3-Clause)"), ["ISC", "BSD-3-Clause"]);
  assert.deepEqual(chosen("Apache-2.0 WITH LLVM-exception OR MIT"), ["Apache-2.0"]);
});

test("what is not understood is not accepted", () => {
  for (const expression of ["", "GPL-2.0-only", "CC-BY-NC-4.0", "(MIT", "MIT Apache-2.0", "SEE LICENSE IN LICENSE", "MIT AND"]) {
    assert.equal(chosen(expression), null, expression);
  }
});
