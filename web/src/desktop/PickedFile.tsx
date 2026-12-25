/** The file for the next analysis, and files dropped on the window, wherever they fall.
 *
 *  The system tells the Rust side about a drop, not the page. The page hears a name and a
 *  handle, and gives the handle back to analyze the file. */

import { FileVideo } from "lucide-react";
import { createContext, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import { useLocation } from "wouter";

import { api, messageOf } from "../api";
import { DROP_EVENT, type DropMessage, type Picked } from "../bindings";
import { useJobsChannel } from "../jobs/JobsProvider";
import { paths } from "../paths";
import { Button, Notice } from "../ui";
import { onDesktopEvent } from "./events";

interface PickedFile {
  picked: Picked | null;
  setPicked: (picked: Picked | null) => void;
}

const PickedFileContext = createContext<PickedFile | null>(null);

export function usePickedFile(): PickedFile {
  const value = useContext(PickedFileContext);
  if (!value) throw new Error("usePickedFile() requires a <PickedFileProvider>");
  return value;
}

export function PickedFileProvider({ children }: { children: ReactNode }) {
  const [picked, setPicked] = useState<Picked | null>(null);
  const [over, setOver] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [, navigate] = useLocation();
  const channel = useJobsChannel();

  useEffect(() => {
    const take = async (items: Picked[]) => {
      const media = items.find((item) => item.kind === "media");
      const folder = items.find((item) => item.kind === "folder");
      if (media) {
        setPicked(media);
        navigate(paths.newAnalysis());
      } else if (folder) {
        const job = await api.importResults(folder.handle);
        channel.upsert(job);
        navigate(paths.analysis(job.id));
      } else if (items[0]) {
        setProblem(`“${items[0].name}” is not a video or audio file.`);
      }
    };
    return onDesktopEvent<DropMessage>(DROP_EVENT, (message) => {
      setOver(message.type === "over");
      if (message.type !== "dropped") return;
      setProblem(null);
      take(message.items).catch((error: unknown) => setProblem(messageOf(error)));
    });
  }, [channel, navigate]);

  const value = useMemo(() => ({ picked, setPicked }), [picked]);
  return (
    <PickedFileContext.Provider value={value}>
      {children}
      {over && (
        <div className="pointer-events-none fixed inset-0 z-50 flex items-center justify-center bg-page/85 p-8">
          <p className="flex items-center gap-3 rounded-card bg-surface px-8 py-6 text-xl font-semibold text-ink shadow-[inset_0_0_0_3px_var(--ink)]">
            <FileVideo size={28} aria-hidden="true" />
            Drop a clip to analyze it, or the folder of an analysis to import it
          </p>
        </div>
      )}
      {problem && (
        <div className="fixed inset-x-4 bottom-4 z-40 mx-auto max-w-xl shadow-2">
          <Notice tone="caution" title="That cannot be added" live>
            <p>{problem}</p>
            <Button size="sm" className="mt-2" onPress={() => setProblem(null)}>
              Close
            </Button>
          </Notice>
        </div>
      )}
    </PickedFileContext.Provider>
  );
}
