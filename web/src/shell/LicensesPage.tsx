/** The licenses of everything inside the application: the text that tools/licenses makes for each
 *  release, as it is. */

import { useEffect, useState } from "react";

import { paths } from "../paths";
import { LinkButton, Notice, PageHeader } from "../ui";
import { useDocumentTitle } from "./useDocumentTitle";

const FILE = "/third-party-licenses.txt";
/** What separates one license from the next in it. */
const RULE = `\n\n${"=".repeat(78)}\n\n`;

type Licenses = { is: "loading" } | { is: "missing" } | { is: "here"; texts: string[] };

async function read(): Promise<Licenses> {
  const response = await fetch(FILE);
  // A path that does not exist is answered with the page of the interface.
  const isText = response.ok && !response.headers.get("Content-Type")?.startsWith("text/html");
  return isText ? { is: "here", texts: (await response.text()).split(RULE) } : { is: "missing" };
}

export function LicensesPage() {
  useDocumentTitle("Licenses");
  const [licenses, setLicenses] = useState<Licenses>({ is: "loading" });
  useEffect(() => {
    read().then(setLicenses, () => setLicenses({ is: "missing" }));
  }, []);

  return (
    <div className="mx-auto flex w-full max-w-4xl flex-col gap-5 px-4 py-6 sm:px-6 sm:py-8">
      <PageHeader
        title="Licenses"
        lede="PhonoTrainer is free software under the GNU General Public License, version 3 or later. This is the work of others that it contains, with the license of each."
        actions={
          <LinkButton href={paths.settings()} variant="secondary">
            Back to Settings
          </LinkButton>
        }
      />
      {licenses.is === "missing" && (
        <Notice title="The list is not here">
          It is made when the application is built. While developing, `npm run build` makes it.
        </Notice>
      )}
      {licenses.is === "here" && (
        <div className="flex flex-col divide-y divide-line">
          {licenses.texts.map((text, index) => (
            // There are hundreds of screens of it: only what is seen is laid out.
            <pre
              key={index}
              className="whitespace-pre-wrap break-words py-5 font-mono text-xs text-ink [contain-intrinsic-size:auto_40rem] [content-visibility:auto]"
            >
              {text}
            </pre>
          ))}
        </div>
      )}
    </div>
  );
}
