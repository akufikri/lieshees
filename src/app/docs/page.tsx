import type { Metadata } from "next";
import Link from "next/link";
import { ArrowRight } from "lucide-react";
import {
  CodeBlock,
  DocsCallout,
  DocsPageHeader,
  DocsPager,
  DocsSection,
  DocsStep,
  DocsStepList,
  DocsTable,
  InlineCode,
} from "@/components/docs-content";
import { DOCS_ITEMS, docsPager } from "@/lib/docs";

export const metadata: Metadata = {
  title: "Documentation",
  description:
    "Run Lieshees, sign in, verify domains, publish policies, and operate Guard.",
};

const { next } = docsPager("/docs/");

export default function DocsOverviewPage() {
  return (
    <>
      <DocsPageHeader
        section="Overview"
        title="Lieshees documentation"
        description="Run the self-hosted control plane, connect a domain, publish a policy, and route traffic through Guard. Each guide uses the commands and API shapes that ship in this repository."
      />

      <div className="grid gap-10">
        <DocsSection
          id="quick-start"
          title="Quick start"
          description="The installer CLI handles the initial runtime, first admin account, and local processes."
        >
          <DocsStepList>
            <DocsStep number="01" title="Start the control plane">
              <p>
                From the repository root, run the launcher. It builds missing
                pieces, creates the runtime directory and first admin account,
                and serves the dashboard and API on the configured port.
              </p>
              <CodeBlock label="terminal">{`pnpm start
# http://127.0.0.1:8081`}</CodeBlock>
            </DocsStep>

            <DocsStep number="02" title="Read the first-run credentials">
              <p>
                The launcher writes the username, password, TOTP secret, and
                recovery codes to{" "}
                <InlineCode>admin-bootstrap.txt</InlineCode> inside the runtime
                directory. Use those credentials to sign in with an
                authenticator code or an unused recovery code.
              </p>
              <p>
                See <Link href="/docs/login/" className="font-medium text-primary underline-offset-4 hover:underline">Sign in</Link>{" "}
                for the full walkthrough, including manual administrator
                creation and API sessions.
              </p>
            </DocsStep>

            <DocsStep number="03" title="Verify a domain">
              <p>
                Add the hostname and upstream origin, publish the one-time DNS
                TXT record, then verify ownership. A verified domain can
                receive policy versions and become active when a policy is
                published.
              </p>
              <p>
                Continue with{" "}
                <Link href="/docs/domains/" className="font-medium text-primary underline-offset-4 hover:underline">
                  Verify a domain
                </Link>
                .
              </p>
            </DocsStep>

            <DocsStep number="04" title="Publish a policy and run Guard">
              <p>
                Start with an observe policy to pass traffic through unchanged,
                then switch to a challenge policy for the routes that need the
                visitor gate. Publishing writes the snapshot Guard validates at
                startup.
              </p>
              <CodeBlock label="terminal">{`pnpm guard
# Guard reads the published snapshot and listens on the Guard port`}</CodeBlock>
            </DocsStep>
          </DocsStepList>

          <DocsCallout tone="info" title="Before exposing traffic">
            Validate Guard on loopback first. Confirm the snapshot version, the
            upstream response, and the challenge behavior for one test route
            before changing public DNS or a reverse proxy.
          </DocsCallout>
        </DocsSection>

        <DocsSection
          id="architecture"
          title="How the pieces fit"
          description="Guard makes routing decisions from a validated local snapshot. The backend owns storage, policy versions, domain verification, and challenge state."
        >
          <div className="rounded-xl border border-border bg-card p-4 sm:p-5">
            <ol className="grid gap-4 text-sm sm:grid-cols-[1fr_auto_1fr_auto_1.1fr] sm:items-center">
              <li className="rounded-lg border border-border bg-background p-3">
                <p className="font-medium text-foreground">Client</p>
                <p className="mt-1 text-xs leading-5 text-muted-foreground">
                  Browser or API request for the protected hostname
                </p>
              </li>
              <li aria-hidden="true" className="hidden text-muted-foreground sm:block">
                <ArrowRight className="mx-auto size-4" strokeWidth={1.5} />
              </li>
              <li className="rounded-lg border border-border bg-background p-3">
                <p className="font-medium text-foreground">Guard</p>
                <p className="mt-1 text-xs leading-5 text-muted-foreground">
                  Host validation, policy snapshot, clearance check, proxy
                </p>
              </li>
              <li aria-hidden="true" className="hidden text-muted-foreground sm:block">
                <ArrowRight className="mx-auto size-4" strokeWidth={1.5} />
              </li>
              <li className="rounded-lg border border-border bg-background p-3">
                <p className="font-medium text-foreground">Upstream or challenge</p>
                <p className="mt-1 text-xs leading-5 text-muted-foreground">
                  Proxied origin response, or the server-authoritative visitor
                  challenge
                </p>
              </li>
            </ol>
            <div className="mt-4 border-t border-border pt-3 text-xs leading-5 text-muted-foreground">
              Backend control plane: verifies domains, versions policy
              documents, stores events and challenge state, and writes the
              snapshot consumed by Guard.
            </div>
          </div>
          <p className="text-sm leading-6 text-muted-foreground">
            Guard never queries the database per request. Publish a policy in
            the control plane when routing behavior changes, then let Guard
            reload the snapshot. The challenge API is proxied to the backend
            only for visitor issuance, moves, and completion.
          </p>
        </DocsSection>

        <DocsSection id="guides" title="Start with a task">
          <div className="grid gap-3 sm:grid-cols-2">
            {DOCS_ITEMS.filter((item) => item.href !== "/docs/").map((item) => {
              const Icon = item.icon;
              return (
                <Link
                  key={item.href}
                  href={item.href}
                  className="group flex min-h-[132px] flex-col rounded-xl border border-border bg-card p-4 transition-colors hover:border-primary/30 hover:bg-[#f8faf6] focus-visible:outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
                >
                  <span className="flex items-start justify-between gap-3">
                    <span className="flex size-8 items-center justify-center rounded-lg bg-accent text-primary">
                      <Icon className="size-4" strokeWidth={1.5} />
                    </span>
                    <ArrowRight
                      className="size-4 text-muted-foreground transition-colors group-hover:text-primary"
                      strokeWidth={1.5}
                    />
                  </span>
                  <span className="mt-3 text-sm font-medium text-foreground">
                    {item.title}
                  </span>
                  <span className="mt-1 text-[13px] leading-5 text-muted-foreground">
                    {item.description}
                  </span>
                </Link>
              );
            })}
          </div>
        </DocsSection>

        <DocsSection
          id="runtime-files"
          title="Runtime files"
          description="Runtime files hold local state and secrets. Keep them out of source control and restrict access to the service account."
        >
          <DocsTable>
            <thead className="border-b border-border bg-muted/50 text-xs text-muted-foreground">
              <tr>
                <th scope="col" className="px-4 py-3 font-medium">
                  Path
                </th>
                <th scope="col" className="px-4 py-3 font-medium">
                  Purpose
                </th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border">
              {[
                ["$LIESHEES_HOME", "Runtime directory; defaults to ~/.lieshees."],
                ["admin-bootstrap.txt", "First-run admin credentials, TOTP secret, and recovery codes; mode 600."],
                ["lieshees.sqlite3", "Control-plane database for domains, policies, events, audit, and challenge state."],
                ["master.key", "Local 32-byte master key for encrypted secret storage."],
                ["snapshot.json", "Validated policy snapshot read by Guard."],
                ["telemetry-spool.sqlite3", "Local Guard telemetry spool when LIESHEES_TELEMETRY=1."],
              ].map(([path, purpose]) => (
                <tr key={path}>
                  <td className="whitespace-nowrap px-4 py-3 align-top">
                    <InlineCode>{path}</InlineCode>
                  </td>
                  <td className="px-4 py-3 align-top text-muted-foreground">
                    {purpose}
                  </td>
                </tr>
              ))}
            </tbody>
          </DocsTable>
        </DocsSection>

        <DocsSection
          id="limits"
          title="Honest scope"
          description="Some controls are intentionally documented as not implemented rather than simulated."
        >
          <p className="text-sm leading-6 text-muted-foreground">
            Request telemetry is opt-in and bounded. Traffic throttling,
            temporary block rules, production decoy routing, master-key
            rotation, and HTTP API-token management are not implemented in the
            current backend. The challenge gate uses server-authoritative state
            and offline clearance checks with bounded static request risk only.
          </p>
          <p className="text-sm leading-6 text-muted-foreground">
            The{" "}
            <Link href="/docs/api/#limits" className="font-medium text-primary underline-offset-4 hover:underline">
              API reference
            </Link>{" "}
            lists the complete current limits and endpoint groups.
          </p>
        </DocsSection>
      </div>

      <DocsPager previous={null} next={next} />
    </>
  );
}
