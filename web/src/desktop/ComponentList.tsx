/** The tools and models the analyses need: what each is for, how much it downloads, and the
 *  buttons to install it or stop. */

import { Check, CircleAlert, Clock, Download, LoaderCircle, X, type LucideIcon } from "lucide-react";
import { useState } from "react";

import { api, messageOf } from "../api";
import type { Component } from "../bindings";
import { fmtBytes } from "../lib/format";
import { Button, cn, Notice, ProgressBar } from "../ui";
import { YtDlpUpdate } from "./YtDlpUpdate";

const STATE: Record<Component["state"]["is"], { icon: LucideIcon; text: string; spins?: boolean }> = {
  missing: { icon: Download, text: "Not installed" },
  installed: { icon: Check, text: "Installed" },
  own: { icon: Check, text: "Your own copy is used" },
  waiting: { icon: Clock, text: "Waiting" },
  installing: { icon: LoaderCircle, text: "Installing", spins: true },
  failed: { icon: CircleAlert, text: "Not installed" },
};

export const isMissing = ({ state }: Component): boolean => state.is === "missing" || state.is === "failed";
export const isReady = ({ state }: Component): boolean => state.is === "installed" || state.is === "own";

interface Props {
  components: readonly Component[];
  /** Those that one button installs together. */
  needed: readonly Component[];
}

export function ComponentList({ components, needed }: Props) {
  const [problem, setProblem] = useState<string | null>(null);
  const missing = needed.filter(isMissing);
  const size = missing.reduce((total, component) => total + component.size, 0);

  const ask = (request: Promise<void>) => {
    setProblem(null);
    request.catch((error: unknown) => setProblem(messageOf(error)));
  };

  return (
    <div className="flex flex-col gap-3">
      {problem && (
        <Notice tone="caution" title="That did not work" live>
          {problem}
        </Notice>
      )}
      {missing.length > 1 && (
        <Button
          icon={Download}
          className="w-fit"
          onPress={() => ask(api.installComponents(missing.map((component) => component.id)))}
        >
          {`Install what an analysis needs (${fmtBytes(size)})`}
        </Button>
      )}
      <ul className="flex flex-col divide-y divide-line">
        {components.map((component) => (
          <Row
            key={component.id}
            component={component}
            onInstall={() => ask(api.installComponents([component.id]))}
            onCancel={() => ask(api.cancelComponent(component.id))}
          />
        ))}
      </ul>
    </div>
  );
}

interface RowProps {
  component: Component;
  onInstall: () => void;
  onCancel: () => void;
}

function Row({ component, onInstall, onCancel }: RowProps) {
  const { name, purpose, size, state, updates } = component;
  const { icon: Icon, text, spins } = STATE[state.is];
  const working = state.is === "waiting" || state.is === "installing";
  return (
    <li className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2 py-3">
      <div className="flex min-w-[min(16rem,100%)] flex-1 flex-col gap-0.5">
        <p className="font-semibold text-ink">
          {name} <span className="text-sm font-normal text-ink-2">· {fmtBytes(size)}</span>
        </p>
        <p className="text-sm text-ink-2">{purpose}</p>
        {state.is === "installing" && (
          <ProgressBar
            label={`Installing ${name}`}
            hideLabel
            value={state.percent}
            valueText={`${state.percent} %`}
            className="mt-1 max-w-xl"
          />
        )}
        {state.is === "failed" && <p className="text-sm text-ink">{state.message}</p>}
        {updates && <YtDlpUpdate component={component} updates={updates} />}
      </div>
      <div className="flex items-center gap-3">
        <span className="flex items-center gap-1.5 text-sm text-ink">
          <Icon size={16} aria-hidden="true" className={cn(spins && "motion-ok:animate-spin")} />
          {text}
        </span>
        {isMissing(component) && (
          <Button size="sm" onPress={onInstall} aria-label={`Install ${name}`}>
            {state.is === "failed" ? "Try again" : "Install"}
          </Button>
        )}
        {working && (
          <Button size="sm" icon={X} onPress={onCancel} aria-label={`Cancel ${name}`}>
            Cancel
          </Button>
        )}
      </div>
    </li>
  );
}
