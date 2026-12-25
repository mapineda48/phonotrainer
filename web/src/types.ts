/** What the interface works with: what the application sends (bindings.ts), and the shapes of
 *  analyses made by earlier versions, which lack some fields. */

import type * as bindings from "./bindings";
import type { AlignedPhone, IntonationUnit, LinkType, Norm, Ratio, Rhythm, Verdict, WordForm } from "./bindings";

export type {
  AlignedPhone,
  Contour,
  ContourPoint,
  CorpusAnalysis,
  CorpusMetrics,
  CorpusReduction,
  CorpusSummary,
  GivenVerdict,
  IntonationUnit,
  JobStatus,
  LinkType,
  NativeContour,
  Norm,
  Observation,
  ObservationKey,
  Occurrence,
  Ratio,
  Review,
  Rhythm,
  SampleItem,
  Take,
  TakeComparison,
  UnitType,
  Verdict,
  WordForm,
  WordVariant,
} from "./bindings";

export interface Word {
  word: string;
  start: number;
  end: number;
  canonical_ipa: string;
  canonical_aligned: AlignedPhone[];
  realized_ipa: string;
  realized_aligned: AlignedPhone[];
  realized_raw_ipa: string;
  attracted_count: number;
  diff_cost: number;
  dict_ipa: string;
  oov: boolean;
  phenomena: string[];
  low_confidence: boolean;
  boundary_link_next: boolean;
  /** The reduced form actually spoken ("wanna", "dunno"). */
  lexical_form: string | null;
  /** The corresponding full form ("want to"). Absent in older analyses. */
  lexical_expansion?: string | null;
  alignment_fallback: boolean;
  /** How a numeral was said ("9.30" → "nine thirty"); absent before rules v3. */
  canonical_text?: string | null;
  /** No dictionary form to compare against: no labels, excluded from the metrics. */
  no_canonical?: boolean;
  /** Absent in older analyses; null when the word does not link. */
  boundary_link_type?: LinkType | null;
  /** Absent in older analyses and with the timit61 engine. */
  form?: WordForm | null;
  /** Labels added by the form scoring, not read off the greedy phones. */
  variant_labels?: string[];
}

export interface F0Stats {
  mean: number | null;
  range: number | null;
  final_contour: string;
  /** Speaker-independent versions (semitones); absent in older analyses. */
  range_st?: number | null;
  final_slope_st?: number | null;
  /** The pitch range adapted to this segment's voice. */
  f0_floor?: number | null;
  f0_ceiling?: number | null;
}

export interface Segment {
  start: number;
  end: number;
  text: string;
  f0_stats: F0Stats;
  /** [t, Hz] every 10 ms. */
  f0_track: [number, number][];
  emphasis_word_idx: number | null;
  words: Word[];
  /** Parallel to `words`, 0–1; absent in older analyses. */
  prominence?: number[];
  word_classes?: ("content" | "function")[];
  intonation_units?: IntonationUnit[];
  rhythm?: Rhythm | null;
}

export interface AnalysisMeta {
  source: string;
  duration: number;
  language: string;
  phonotrainer_version: string;
  /** Absent in older analyses, which were all made with the espeak engine. */
  phone_engine?: string | null;
  models: { asr: string; phones: string; alignment: string };
  attraction: boolean;
  phone_cleanup: { normalized_phones: number; attracted_phones: number };
  /** Dialogue isolated from music and effects before analyzing. */
  dialogue_separation?: {
    applied: boolean;
    model?: string | null;
    audio?: string | null;
    seconds?: number | null;
    error?: string | null;
  } | null;
  form_scoring?: { weak_margin: number; h_drop_margin: number } | null;
  /** Version of the labeling rules (phenomena.RULES_VERSION); absent in older analyses. */
  rules_version?: number | null;
}

export type FinalTOutcome = "released" | "flap" | "glottal" | "unreleased" | "other";

/** summary.metrics: how reduced this speech is. */
export interface Metrics {
  version: number;
  engine: string | null;
  rules?: number | null;
  words: {
    total: number;
    analyzed: number;
    low_confidence: number;
    low_confidence_pct: number | null;
    /** Words with no dictionary form to compare against (excluded from the measures). */
    no_canonical?: number;
  };
  deviate: Ratio;
  segment_loss: Ratio;
  syllable_loss: Ratio;
  schwa_share: Ratio;
  function_words: Ratio;
  weak_forms: {
    greedy: Ratio;
    variant: (Ratio & { weak: number; strong: number; uncertain: number }) | null;
  };
  flapping: Ratio;
  glottal_before_syllabic_n: Ratio;
  glottal_prevocalic: Ratio;
  final_t_prevocalic: Record<FinalTOutcome, number> & { of: number };
  labels: Record<string, number>;
  labels_per_100_words: Record<string, number>;
  rhythm: Rhythm | null;
}

export interface Analysis {
  meta: AnalysisMeta;
  segments: Segment[];
  summary: { phenomena_counts: Record<string, number>; metrics?: Metrics | null };
}

/** What can be chosen for an analysis. */
export type JobOptions = bindings.AnalysisOptions;

/** The report has no command yet, so nothing tells whether it is there. */
export type Job = bindings.Job & { has_report?: boolean };

/** The pitch of a recording, of the clip or of the learner: they are measured the same way. */
export type PitchContour = Omit<bindings.NativeContour, "audio" | "segment">;

export interface Family {
  key: string;
  label: string;
  members: string[];
  member_labels: string[];
}

/** The report's advice: say it yourself, or learn to recognize it. */
export interface Practice {
  practice: "produce" | "understand";
  register: "universal" | "casual" | "marked";
  why: string;
}

export interface Reference {
  families: Family[];
  family_of: Record<string, string>;
  labels: Record<string, string>;
  /** What each phenomenon is, in one sentence and with an example. */
  descriptions: Record<string, string>;
  /** Per phenomenon label and per lexical reduced form ("gonna"). */
  practice?: Record<string, Practice>;
  lexical_practice?: Record<string, Practice>;
  link_types?: LinkType[];
  /** Multi-character IPA symbols, longest first. */
  ipa_tokens: string[];
  verdicts: Verdict[];
  /** What summary.metrics is compared against, and what each measure is. */
  metrics_reference?: Record<string, Norm>;
  metric_labels?: Record<string, string>;
  options: {
    whisper_models: JobOptions["whisper_model"][];
    /** The engine of new analyses and the one of earlier versions. */
    phone_engine_notes: { timit61: string; espeak: string };
    defaults: JobOptions;
  };
  review: { default_n: number; default_seed: number; max_n: number };
  /** Record yourself. */
  recording: RecordingLimits;
}

export interface RecordingLimits {
  /** The interface stops recording here. */
  max_seconds: number;
  min_seconds: number;
  max_span_seconds: number;
}
