/** Why an analysis could not start, with what to do about it: install what is missing, or
 *  nothing but the reason. */

import { ApiError, messageOf } from "../api";
import { useComponents } from "../hooks/useDesktop";
import { Notice } from "../ui";
import { ComponentList, isReady } from "./ComponentList";

export function NotStarted({ error, title }: { error: unknown; title: string }) {
  if (error instanceof ApiError && error.code === "missing_components") {
    return <Missing ids={error.components} title={title} />;
  }
  return (
    <Notice tone="caution" title={title} live>
      {messageOf(error)}
    </Notice>
  );
}

function Missing({ ids, title }: { ids: readonly string[]; title: string }) {
  const needed = (useComponents() ?? []).filter((component) => ids.includes(component.id));
  if (needed.length > 0 && needed.every(isReady)) {
    return (
      <Notice title="Everything is installed" live>
        You can start the analysis now.
      </Notice>
    );
  }
  return (
    <Notice tone="caution" title={title} live>
      <p>It needs components that are not installed yet. They are downloaded once and stay on this computer.</p>
      <ComponentList components={needed} needed={needed} />
    </Notice>
  );
}
