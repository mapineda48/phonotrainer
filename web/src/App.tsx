/** App root: display settings, routing, the phenomenon taxonomy from the application, and
 *  the shell around the routed page. */

import { useEffect, useState, type ReactNode } from "react";
import { RouterProvider } from "react-aria-components";
import { Router, useLocation } from "wouter";

import { api } from "./api";
import { PickedFileProvider } from "./desktop/PickedFile";
import { useJobs } from "./hooks/useJobs";
import { ReferenceProvider } from "./reference";
import { AppRoutes } from "./routes";
import { SettingsProvider } from "./settings/SettingsProvider";
import { AppShell } from "./shell/AppShell";
import type { Reference } from "./types";

/** Lets React Aria links and menu items navigate client-side through wouter. */
export function AriaRouterBridge({ children }: { children: ReactNode }) {
  const [, navigate] = useLocation();
  return (
    <RouterProvider navigate={(href) => navigate(href)} useHref={(href) => href}>
      {children}
    </RouterProvider>
  );
}

function Message({ children }: { children: ReactNode }) {
  return (
    <div className="mx-auto flex min-h-dvh max-w-xl flex-col items-center justify-center gap-2 px-6 text-center text-base text-ink">
      {children}
    </div>
  );
}

function Workbench() {
  // Listen to the jobs from the start, not when the first page asks for it: the
  // analyses (and their progress) are then ready on whichever page opens.
  useJobs();
  const [reference, setReference] = useState<Reference | null>(null);
  const [referenceError, setReferenceError] = useState<unknown>(null);

  useEffect(() => {
    api
      .reference()
      .then(setReference)
      .catch(setReferenceError);
  }, []);

  if (referenceError) {
    return (
      <Message>
        <p className="font-semibold">
          PhonoTrainer could not start: {referenceError instanceof Error ? referenceError.message : String(referenceError)}
        </p>
      </Message>
    );
  }
  if (!reference) return <Message>Loading…</Message>;

  return (
    <ReferenceProvider value={reference}>
      <PickedFileProvider>
        <AppShell>
          <AppRoutes />
        </AppShell>
      </PickedFileProvider>
    </ReferenceProvider>
  );
}

export default function App() {
  return (
    <SettingsProvider>
      <Router>
        <AriaRouterBridge>
          <Workbench />
        </AriaRouterBridge>
      </Router>
    </SettingsProvider>
  );
}
