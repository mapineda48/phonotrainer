/** Corpus data for the Insights page: the overview (stats, analyses, reduction), and the
 *  occurrences + word variants whenever their filters change. Both are read again while the
 *  library is still filling the corpus. */

import { useEffect, useRef, useState } from "react";

import { api, messageOf } from "../../api";
import type { Phenomenon } from "../../bindings";
import type { CorpusAnalysis, CorpusReduction, CorpusSummary, Occurrence, WordVariant } from "../../types";

/** How long the corpus is left alone while it is being filled (ms). */
const PAUSE_MS = 1000;

export interface Overview {
  stats: CorpusSummary | null;
  analyses: CorpusAnalysis[];
  /** null while loading or when unavailable: the rest of the page must not wait for it. */
  reduction: CorpusReduction | null;
  /** How many times it has been read again. */
  revision: number;
  error: string | null;
}

export function useOverview(): Overview {
  const [state, setState] = useState<Overview>({
    stats: null, analyses: [], reduction: null, revision: 0, error: null,
  });
  useEffect(() => {
    let alive = true;
    let timer: number | undefined;
    const read = async () => {
      // Old analyses are measured on first ask: this may take a moment, and it may fail
      // without taking the rest of the page down.
      const reduction = api.corpusReduction().catch(() => null);
      try {
        const [stats, { items }] = await Promise.all([api.corpusStats(), api.corpusAnalyses()]);
        if (!alive) return;
        setState((s) => ({ ...s, stats, analyses: items, revision: s.stats ? s.revision + 1 : 0, error: null }));
        if (stats.pending > 0) timer = window.setTimeout(() => void read(), PAUSE_MS);
      } catch (error) {
        if (alive) setState((s) => ({ ...s, error: messageOf(error) }));
      }
      const measured = await reduction;
      if (alive && measured) setState((s) => ({ ...s, reduction: measured }));
    };
    void read();
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, []);
  return state;
}

export interface OccurrenceState {
  items: Occurrence[];
  total: number;
  variants: WordVariant[] | null;
  busy: boolean;
  error: string | null;
}

/** How many occurrences one request brings back (most divergent first). */
export const OCCURRENCE_LIMIT = 200;

/** `revision` is that of the overview: the same filters are read again when it grows. */
export function useOccurrences(phenomenon: Phenomenon | null, word: string, revision: number): OccurrenceState {
  const [state, setState] = useState<OccurrenceState>({
    items: [], total: 0, variants: null, busy: true, error: null,
  });
  /** Responses to superseded requests are dropped: the newest always wins. */
  const request = useRef(0);

  useEffect(() => {
    const token = ++request.current;
    setState((s) => ({ ...s, busy: true, error: null }));
    const query = { phenomenon, word, limit: OCCURRENCE_LIMIT };
    Promise.all([api.corpusOccurrences(query), word ? api.corpusVariants(word) : Promise.resolve(null)])
      .then(([occurrences, variants]) => {
        if (token !== request.current) return;
        setState({
          items: occurrences.items,
          total: occurrences.total,
          variants: variants ? variants.variants : null,
          busy: false,
          error: null,
        });
      })
      .catch((err: unknown) => {
        if (token !== request.current) return;
        setState((s) => ({ ...s, busy: false, error: messageOf(err) }));
      });
  }, [phenomenon, word, revision]);

  return state;
}

/** The phone engine an indexed analysis was made with. */
export function engineOf(entry: CorpusAnalysis): string {
  if (entry.metrics?.engine) return entry.metrics.engine;
  if (entry.phone_model) return entry.phone_model.toLowerCase().includes("timit") ? "timit61" : "espeak";
  return "espeak";
}

/** Short display names; the key stays visible next to it where precision matters. */
export const ENGINE_NAME: Record<string, string> = {
  timit61: "TIMIT-61",
  espeak: "espeak",
};

export const engineName = (engine: string): string => ENGINE_NAME[engine] ?? engine;
