/** New analysis: pick the material (a file on this computer or a link), decide how to analyze
 *  it, start, and watch the pipeline's steps. Every option says in one line what it changes. */

import { ArrowLeft, CircleStop, FileVideo, FolderInput, FolderOpen, HardDrive, Link2, Play } from "lucide-react";
import { useState } from "react";
import { useLocation } from "wouter";

import { api, messageOf } from "../../api";
import type { MediaChoice } from "../../bindings";
import { NotStarted } from "../../desktop/NotStarted";
import { usePickedFile } from "../../desktop/PickedFile";
import { Explain } from "../../didactic/Explain";
import { useAppInfo } from "../../hooks/useDesktop";
import { useJob } from "../../hooks/useJobs";
import { useJobsChannel } from "../../jobs/JobsProvider";
import { paths } from "../../paths";
import { useReference } from "../../reference";
import type { Job, JobOptions } from "../../types";
import {
  Button,
  ButtonRow,
  Card,
  Disclosure,
  JobStepper,
  LinkButton,
  Notice,
  PageHeader,
  Select,
  Switch,
  Tab,
  TabList,
  TabPanel,
  Tabs,
  TextField,
} from "../../ui";
import { JobFailureNotice, RunAgain } from "./JobFailure";
import { isActive, rememberJob } from "./jobInfo";

type Source = "file" | "link";

const MODEL_HINT: Record<string, string> = {
  tiny: "fastest, least accurate",
  base: "fast",
  small: "balanced, the default",
  medium: "most accurate, slowest",
};

export function NewAnalysisPage() {
  const [started, setStarted] = useState<Job | null>(null);
  const { picked } = usePickedFile();
  // a file dropped while the last analysis is on screen starts another
  if (started && !picked) {
    return <Started key={started.id} initial={started} onStarted={setStarted} onAnother={() => setStarted(null)} />;
  }
  return <NewAnalysisForm onStarted={setStarted} />;
}

function NewAnalysisForm({ onStarted }: { onStarted: (job: Job) => void }) {
  const reference = useReference();
  const channel = useJobsChannel();
  const info = useAppInfo();
  const { picked, setPicked } = usePickedFile();
  const [, navigate] = useLocation();
  const [options, setOptions] = useState<JobOptions>(reference.options.defaults);
  const [source, setSource] = useState<Source>("file");
  const [url, setUrl] = useState("");
  const [audioOnly, setAudioOnly] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);

  // a file that arrives, by the dialog or dropped, is what the learner wants now
  const [shown, setShown] = useState(picked);
  if (picked !== shown) {
    setShown(picked);
    if (picked) setSource("file");
  }

  const set = <K extends keyof JobOptions>(key: K, value: JobOptions[K]) =>
    setOptions((current) => ({ ...current, [key]: value }));

  const link = url.trim();
  const choice: MediaChoice | null =
    source === "file"
      ? picked && { from: "file", handle: picked.handle }
      : link
        ? { from: "link", url: link, audio_only: audioOnly }
        : null;
  // whoever cannot tell is not a version that cannot
  const canAnalyze = info?.can_analyze ?? true;

  const attempt = async (action: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (err) {
      setError(err);
    } finally {
      setBusy(false);
    }
  };

  const chooseFile = () =>
    attempt(async () => {
      const file = await api.chooseMedia();
      if (file) setPicked(file);
    });

  const importResults = () =>
    attempt(async () => {
      const folder = await api.chooseResults();
      if (!folder) return;
      const job = await api.importResults(folder.handle);
      channel.upsert(job);
      rememberJob(job.id);
      navigate(paths.analysis(job.id));
    });

  const start = () => {
    if (!choice || busy) return;
    void attempt(async () => {
      const job = await api.createJob(choice, options);
      // the answer is applied at once; the event confirms it
      channel.upsert(job);
      rememberJob(job.id);
      setPicked(null);
      onStarted(job);
    });
  };

  return (
    <div className="mx-auto flex w-full max-w-4xl flex-col gap-5 px-4 py-6 sm:px-6 sm:py-8">
      <PageHeader
        eyebrow={
          <LinkButton href={paths.library()} variant="quiet" size="sm" icon={ArrowLeft} className="-ml-3 w-fit">
            Library
          </LinkButton>
        }
        title="New analysis"
        lede="Pick a clip of native English speech. Short, clear dialogue (30–60 seconds) teaches the most."
      />

      {!canAnalyze && (
        <Notice tone="caution" title="This version cannot analyze clips yet">
          The engines that listen to a clip are not part of it. You can import and study analyses that were made
          elsewhere.
        </Notice>
      )}

      <Card title="1. Choose the clip" description="Where is the video or audio you want to study?">
        <Tabs selectedKey={source} onSelectionChange={(key) => setSource(key as Source)}>
          <TabList aria-label="Where the clip comes from">
            <Tab id="file">
              <HardDrive size={16} aria-hidden="true" /> On this computer
            </Tab>
            <Tab id="link">
              <Link2 size={16} aria-hidden="true" /> YouTube link
            </Tab>
          </TabList>

          <TabPanel id="file" className="pt-4">
            <div className="flex flex-col items-center gap-3 rounded-card border-2 border-dashed border-line-strong bg-surface-2 px-6 py-8 text-center">
              <FileVideo size={28} aria-hidden="true" className="text-ink-2" />
              <p className="max-w-full break-words text-base text-ink" role="status">
                {picked ? (
                  <>
                    Chosen: <strong>{picked.name}</strong>
                  </>
                ) : (
                  "Drop a video or audio file on this window"
                )}
              </p>
              <Button icon={FolderOpen} onPress={() => void chooseFile()} isDisabled={busy}>
                {picked ? "Choose another file…" : "Choose a file…"}
              </Button>
              <p className="text-xs text-ink-muted">The file stays where it is: nothing is copied.</p>
            </div>
          </TabPanel>

          <TabPanel id="link" className="flex flex-col gap-3 pt-4">
            <TextField
              label="YouTube URL"
              type="url"
              value={url}
              onChange={setUrl}
              placeholder="https://www.youtube.com/watch?v=…"
              description="Downloading may breach the platform's terms of service; that responsibility is yours."
            />
            <Switch
              isSelected={audioOnly}
              onChange={setAudioOnly}
              description="Faster, but there is no video to watch next to the transcript."
            >
              Download the audio only
            </Switch>
          </TabPanel>
        </Tabs>
      </Card>

      <Card title="2. Choose how to analyze it" description="The defaults suit most clips.">
        <div className="flex flex-col gap-5">
          <div className="flex flex-col gap-1.5">
            <Switch
              isSelected={options.separate_dialogue}
              onChange={(value) => set("separate_dialogue", value)}
              description="Slower (about 0.7× the clip's length), but much better on films and series with music. You can still listen to the original mix."
            >
              Separate the dialogue from music and effects
            </Switch>
            <Explain term="separation" className="pl-14 text-sm text-ink-2">
              Why separate?
            </Explain>
          </div>

          <Select
            label="Speech model (Whisper)"
            items={reference.options.whisper_models.map((model) => ({
              id: model,
              label: model,
              description: MODEL_HINT[model],
            }))}
            value={options.whisper_model}
            onChange={(value) => set("whisper_model", value as JobOptions["whisper_model"])}
            description="It writes down the words; bigger models make fewer mistakes but take longer."
            className="w-fit"
          />

          <Disclosure title="Advanced" defaultExpanded={false}>
            <TextField
              label="Language code"
              value={options.language}
              onChange={(value) => set("language", value)}
              description="The spoken language. PhonoTrainer is built for English (en)."
              className="max-w-48"
            />
          </Disclosure>
        </div>
      </Card>

      {error !== null && <NotStarted title="That did not work" error={error} />}

      <ButtonRow className="justify-end">
        <Button variant="primary" size="lg" icon={Play} isDisabled={!choice || !canAnalyze || busy} onPress={start}>
          Start analysis
        </Button>
      </ButtonRow>

      <Card
        title="Already have results?"
        description={
          <>
            Import a folder that contains <code>analysis.json</code> and study it here without analyzing again. The
            folder stays where it is.
          </>
        }
      >
        <Button icon={FolderInput} onPress={() => void importResults()} isDisabled={busy}>
          Import results…
        </Button>
      </Card>
    </div>
  );
}

interface StartedProps {
  initial: Job;
  onStarted: (job: Job) => void;
  onAnother: () => void;
}

/** After "Start analysis": the steps, live, and what to do next. */
function Started({ initial, onStarted, onAnother }: StartedProps) {
  const job = useJob(initial.id) ?? initial;
  const [problem, setProblem] = useState<string | null>(null);
  const active = isActive(job);

  const cancel = () => {
    setProblem(null);
    api.cancelJob(job.id).catch((error: unknown) => setProblem(messageOf(error)));
  };

  const title =
    job.status === "done"
      ? "The analysis is ready"
      : job.status === "error"
        ? "The analysis failed"
        : job.status === "cancelled"
          ? "The analysis was cancelled"
          : "Analysis started";

  return (
    <div className="mx-auto flex w-full max-w-3xl flex-col gap-5 px-4 py-6 sm:px-6 sm:py-8">
      <PageHeader
        title={title}
        lede={
          active
            ? "You can leave this page: the analysis keeps running and the library shows its progress. The first one starts slowly, because the models have to be loaded."
            : undefined
        }
      />
      <Card title={job.source}>
        <JobStepper job={job} />
      </Card>

      <JobFailureNotice job={job} />
      {problem && (
        <Notice tone="caution" title="That did not work" live>
          {problem}
        </Notice>
      )}

      <ButtonRow>
        {job.status === "done" ? (
          <LinkButton href={paths.analysis(job.id)} variant="primary" icon={Play}>
            Open the analysis
          </LinkButton>
        ) : (
          <LinkButton href={paths.analysis(job.id)} variant="secondary">
            Open the analysis view
          </LinkButton>
        )}
        {active && (
          <Button icon={CircleStop} onPress={cancel} isDisabled={job.cancelling}>
            {job.cancelling ? "Cancelling…" : "Cancel"}
          </Button>
        )}
        <RunAgain job={job} onStarted={onStarted} />
        <Button variant="quiet" onPress={onAnother}>
          Analyze another clip
        </Button>
        <LinkButton href={paths.library()} variant="quiet">
          Back to the library
        </LinkButton>
      </ButtonRow>
    </div>
  );
}
