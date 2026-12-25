/** Corpus data for Learn and Practice: loading hooks, picking clean examples, and
 *  splitting an IPA string into the inventory's symbols. */

import { useEffect, useState } from "react";

import { api, messageOf } from "../../api";
import { bareSymbol } from "../../articulation/phones";
import type { OccurrenceQuery } from "../../bindings";
import type { CorpusSummary, Occurrence } from "../../types";

export type Loadable<T> =
  | { status: "loading" }
  | { status: "ready"; data: T }
  | { status: "error"; message: string };

/** Run `load` once per `key`; a newer key wins over a slower older request, whose signal says
 *  that nobody waits for it any more. */
export function useLoad<T>(key: string, load: (signal: AbortSignal) => Promise<T>): Loadable<T> {
  const [state, setState] = useState<Loadable<T>>({ status: "loading" });
  useEffect(() => {
    const controller = new AbortController();
    const { signal } = controller;
    setState({ status: "loading" });
    load(signal).then(
      (data) => signal.aborted || setState({ status: "ready", data }),
      (error: unknown) => signal.aborted || setState({ status: "error", message: messageOf(error) }),
    );
    return () => controller.abort();
    // `load` is described by `key`
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);
  return state;
}

/** How long the corpus is left alone while it is being filled (ms). */
const PAUSE_MS = 500;

/** The size of the corpus, once it has something. It is empty for a moment while the library
 *  fills it (the first time it is opened, or when its index has to be made again), and that must
 *  not be taken for a library without analyses. */
export async function filledCorpus(signal: AbortSignal): Promise<CorpusSummary> {
  for (;;) {
    const stats = await api.corpusStats();
    if (stats.analyses > 0 || stats.pending === 0 || signal.aborted) return stats;
    await new Promise((resolve) => setTimeout(resolve, PAUSE_MS));
  }
}

export function useCorpusStats(): Loadable<CorpusSummary> {
  return useLoad("corpus-stats", filledCorpus);
}

export function useOccurrences(key: string, query: OccurrenceQuery): Loadable<Occurrence[]> {
  return useLoad(key, async (signal) => {
    await filledCorpus(signal);
    return (await api.corpusOccurrences(query)).items;
  });
}

/** How many times each phenomenon was found, or an empty map while loading/on error. */
export function phenomenonCounts(stats: Loadable<CorpusSummary>): Map<string, number> {
  const counts = new Map<string, number>();
  if (stats.status === "ready") for (const row of stats.data.phenomena) counts.set(row.phenomenon, row.count);
  return counts;
}

/** Can this occurrence be trusted as an example? */
export function isClear(occurrence: Occurrence): boolean {
  return !occurrence.low_confidence && !occurrence.too_short;
}

/** Up to `limit` clean examples: one per word, clearest alignment first (the
 *  occurrences arrive most divergent first, and the most divergent are mostly noise). */
export function pickExamples(occurrences: readonly Occurrence[], limit = 8): Occurrence[] {
  const seen = new Set<string>();
  const out: Occurrence[] = [];
  const sorted = occurrences.filter(isClear).sort((a, b) => a.diff_cost - b.diff_cost);
  for (const occurrence of sorted) {
    const key = occurrence.word.toLowerCase().replace(/[^a-z']/g, "");
    if (!key || seen.has(key)) continue;
    seen.add(key);
    out.push(occurrence);
    if (out.length >= limit) break;
  }
  return out;
}

/** Boundary phenomena happen between two words: the clip runs into the next one. */
export function clipPadding(family: string | null | undefined): { padBefore: number; padAfter: number } {
  return family === "boundary" ? { padBefore: 0.12, padAfter: 0.45 } : { padBefore: 0.1, padAfter: 0.12 };
}

const COMBINING = /[̀-ͯːˑ]/;
const IGNORED = /[\sˈˌ‿.|]/;

/** Split an IPA string into symbols: the inventory's multi-character symbols first
 *  (`multi`, longest first — the reference's `ipa_tokens`), otherwise one character plus
 *  any combining marks and length marks that follow it. Stress marks are dropped. */
export function tokenizeIpa(text: string, multi: readonly string[]): string[] {
  const out: string[] = [];
  let i = 0;
  while (i < text.length) {
    const char = text[i];
    if (IGNORED.test(char)) {
      i += 1;
      continue;
    }
    const token = multi.find((candidate) => text.startsWith(candidate, i));
    if (token) {
      out.push(token);
      i += token.length;
      continue;
    }
    let j = i + 1;
    while (j < text.length && COMBINING.test(text[j])) j += 1;
    out.push(text.slice(i, j));
    i = j;
  }
  return out;
}

/** Does this IPA string contain the symbol (ignoring length marks)? */
export function containsSymbol(text: string | null | undefined, symbol: string, multi: readonly string[]): boolean {
  if (!text) return false;
  const target = bareSymbol(symbol);
  return tokenizeIpa(text, multi).some((token) => bareSymbol(token) === target);
}

/** Dictionary IPA without stress marks: comparable with a realized string. */
export const stripStress = (ipa: string): string => ipa.replace(/[ˈˌ]/g, "");

/** A transcript word without the punctuation Whisper attaches to it ("order." → "order"). */
export function displayWord(word: string): string {
  return word.replace(/^[^\p{L}\p{N}']+|[^\p{L}\p{N}']+$/gu, "") || word;
}

export function capitalize(text: string): string {
  return text ? text[0].toUpperCase() + text.slice(1) : text;
}
