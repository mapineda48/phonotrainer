CREATE TABLE analyses (
    -- The highest is the latest indexed. Never given twice, so that it tells whether an analysis
    -- was indexed again.
    sequence        INTEGER PRIMARY KEY AUTOINCREMENT,
    job             TEXT    NOT NULL UNIQUE,
    indexed_at      TEXT    NOT NULL,
    document        TEXT    NOT NULL,
    source          TEXT    NOT NULL,
    -- What recording this is, whatever its file is called. NULL when it is too short to tell.
    material        TEXT,
    duration        REAL    NOT NULL,
    segments        INTEGER NOT NULL,
    words           INTEGER NOT NULL,
    attraction      INTEGER NOT NULL,
    phone_model     TEXT    NOT NULL,
    engine          TEXT,
    metrics_version INTEGER NOT NULL,
    metrics         TEXT    NOT NULL
) STRICT;

CREATE TABLE words (
    job              TEXT    NOT NULL REFERENCES analyses (job) ON DELETE CASCADE,
    segment          INTEGER NOT NULL,
    word_idx         INTEGER NOT NULL,
    word             TEXT    NOT NULL,
    -- The word as it is looked up: see `word_key`.
    key              TEXT    NOT NULL,
    t_start          REAL    NOT NULL,
    t_end            REAL    NOT NULL,
    dict_ipa         TEXT    NOT NULL,
    canonical_ipa    TEXT    NOT NULL,
    realized_ipa     TEXT    NOT NULL,
    realized_raw_ipa TEXT    NOT NULL,
    diff_cost        REAL    NOT NULL,
    attracted_count  INTEGER NOT NULL,
    low_confidence   INTEGER NOT NULL,
    oov              INTEGER NOT NULL,
    lexical_form     TEXT,
    too_short        INTEGER NOT NULL,
    label_count      INTEGER NOT NULL,
    PRIMARY KEY (job, segment, word_idx)
) STRICT, WITHOUT ROWID;

CREATE TABLE labels (
    job           TEXT    NOT NULL REFERENCES analyses (job) ON DELETE CASCADE,
    segment       INTEGER NOT NULL,
    word_idx      INTEGER NOT NULL,
    label         TEXT    NOT NULL,
    -- Copied from the word, so that one index both finds the occurrences of a label and has them
    -- in the order they are listed in.
    too_short     INTEGER NOT NULL,
    diff_cost     REAL    NOT NULL,
    has_canonical INTEGER NOT NULL,
    PRIMARY KEY (job, segment, word_idx, label)
) STRICT, WITHOUT ROWID;

-- Every index is in the order of the listings, so that the first occurrences are read without
-- sorting the rest.
CREATE INDEX labeled_words ON words
    (too_short, diff_cost DESC, job, segment, word_idx, key, label_count)
    WHERE label_count > 0 AND canonical_ipa <> '';
CREATE INDEX words_by_key ON words
    (key, too_short, diff_cost DESC, job, segment, word_idx);
CREATE INDEX words_by_label ON labels
    (label, too_short, diff_cost DESC, job, segment, word_idx)
    WHERE has_canonical = 1;
