// Whether something under a license can be part of a program under GPL-3.0-or-later.

/** Compatible according to https://www.gnu.org/licenses/license-list.html, or with terms that ask
 *  for no more than those do. Add one only after reading it. */
const COMPATIBLE = new Set([
  "0BSD",
  "Apache-2.0", // with version 3, not with version 2
  "BSD-2-Clause",
  "BSD-3-Clause",
  "BSL-1.0",
  "CC0-1.0",
  "GPL-3.0-or-later",
  "ISC",
  "MIT",
  "MIT-0",
  "MPL-2.0", // unless a file says "Incompatible With Secondary Licenses"
  "OFL-1.1", // fonts, which are only next to the program
  "Unicode-3.0",
  "Unlicense",
  "Zlib",
]);

/** The licenses to use something under, out of an SPDX expression. `null` when no choice is
 *  compatible, or when the expression cannot be understood. */
export function chosen(expression) {
  // Old manifests write `MIT/Apache-2.0` for a choice.
  const tokens = expression.replaceAll("/", " OR ").match(/[()]|[^\s()]+/g) ?? [];
  const either = () => {
    const options = [both()];
    while (tokens[0] === "OR") options.push((tokens.shift(), both()));
    return options.find((option) => option !== null) ?? null;
  };
  const both = () => {
    const parts = [one()];
    while (tokens[0] === "AND") parts.push((tokens.shift(), one()));
    return parts.includes(null) ? null : [...new Set(parts.flat())];
  };
  const one = () => {
    const token = tokens.shift();
    if (token === "(") {
      const inside = either();
      return tokens.shift() === ")" ? inside : null;
    }
    if (tokens[0] === "WITH") {
      // An exception only adds permissions.
      tokens.shift();
      tokens.shift();
    }
    return COMPATIBLE.has(token) ? [token] : null;
  };
  const found = either();
  return tokens.length === 0 ? found : null;
}
