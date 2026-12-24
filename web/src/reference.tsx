/** The phenomenon taxonomy, from the Rust side (the `reference` command).
 *
 *  The UI keeps no copy of its own for labels or families: if the rules gain a phenomenon
 *  tomorrow, it shows up here without touching the interface.
 */

import { createContext, useContext } from "react";

import type { LinkType, Practice, Reference } from "./types";

const ReferenceContext = createContext<Reference | null>(null);

export const ReferenceProvider = ReferenceContext.Provider;

export function useReference(): Reference {
  const reference = useContext(ReferenceContext);
  if (!reference) throw new Error("useReference() requires a <ReferenceProvider>");
  return reference;
}

export const phenomenonLabel = (reference: Reference, name: string): string =>
  reference.labels[name] ?? name;

export const phenomenonDescription = (reference: Reference, name: string): string =>
  reference.descriptions?.[name] ?? "";

/** The report's advice for a phenomenon (absent on older servers). */
export const phenomenonPractice = (reference: Reference, name: string): Practice | null =>
  reference.practice?.[name] ?? null;

/** The advice for a lexical reduced form ("gonna", "tryna"). */
export const lexicalPractice = (reference: Reference, form: string): Practice | null =>
  reference.lexical_practice?.[form.toLowerCase()] ?? null;

export const LINK_TYPE_LABEL: Record<LinkType, string> = {
  consonant: "consonant → vowel",
  r: "linking r",
  glide_w: "glide [w]",
  glide_j: "glide [j]",
};
