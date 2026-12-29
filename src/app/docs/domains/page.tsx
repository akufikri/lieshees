import type { Metadata } from "next";
import Link from "next/link";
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
import { docsPager } from "@/lib/docs";

export const metadata: Metadata = {
  title: "Verify a domain",
  description:
    "Add a hostname and upstream, publish the one-time DNS TXT record, and verify domain ownership.",
};

const { previous, next } = docsPager("/docs/domains/");

export default function DocsDomainsPage() {
  return (
    <>
      <DocsPageHeader
        section="Verify a domain"
        title="Verify domain ownership"
        description="A domain record connects a public hostname to one upstream origin. The hostname stays pending until a DNS TXT record proves control. Policy publishing becomes available after verification."
      />

      <div className="grid gap-10">
        <DocsSection
          id="prerequisites"
          title="What you need"
        >
          <ul className="grid gap-2 text-sm leading-6 text-muted-foreground">
            <li className="flex gap-3">
              <span className="mt-2.5 size-1.5 shrink-0 rounded-full bg-primary" />
              <span>
                The public hostname you want to protect, for example{" "}
                <InlineCode>app.example.com</InlineCode>.
              </span>
            </li>
            <li className="flex gap-3">
              <span className="mt-2.5 size-1.5 shrink-0 rounded-full bg-primary" />
              <span>
                An upstream origin reachable by Guard: an{" "}
                <InlineCode>http://</InlineCode> or{" "}
                <InlineCode>https://</InlineCode> URL with no username,
                password, path, query, or fragment.
              </span>
            </li>
            <li className="flex gap-3">
              <span className="mt-2.5 size-1.5 shrink-0 rounded-full bg-primary" />
              <span>
                Access to the DNS zone for the hostname. The TXT record must be
                publicly resolvable before verification.
              </span>
            </li>
          </ul>
        </DocsSection>

        <DocsSection
          id="steps"
          title="Step-by-step verification"
          description="You can complete these steps in the dashboard or with the admin API. Use the same flow either way."
        >
          <DocsStepList>
            <DocsStep number="01" title="Add the domain">
              <p>
                In the dashboard open{" "}
                <strong className="font-medium text-foreground">Domains</strong>{" "}
                and create a domain with the hostname and upstream. The API
                equivalent returns a one-time verification token in the
                response.
              </p>
              <CodeBlock label="http">{`POST /api/v1/domains
Content-Type: application/json

{
  "hostname": "app.example.com",
  "upstream": "https://origin.example.com"
}`}</CodeBlock>
              <DocsCallout tone="warning" title="Copy the token now">
                The backend stores only a hash of the verification token. The
                raw value is returned only when the domain is created or the
                token is reissued. It expires after 24 hours.
              </DocsCallout>
            </DocsStep>

            <DocsStep number="02" title="Create the DNS TXT record">
              <p>
                Publish a TXT record with the exact name and value returned by
                the backend. Do not add a path, port, or CNAME at this step; use
                a TXT record at the verification name.
              </p>
              <DocsTable>
                <thead className="border-b border-border bg-muted/50 text-xs text-muted-foreground">
                  <tr>
                    <th scope="col" className="px-4 py-3 font-medium">
                      Field
                    </th>
                    <th scope="col" className="px-4 py-3 font-medium">
                      Example
                    </th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-border">
                  {[
                    ["Record type", "TXT"],
                    ["Record name", "_lieshees-verify.app.example.com"],
                    ["Record value", "<token returned by Lieshees>"],
                    ["TTL", "Provider default or 60 seconds"],
                  ].map(([field, value]) => (
                    <tr key={field}>
                      <td className="whitespace-nowrap px-4 py-3 align-top font-medium text-foreground">
                        {field}
                      </td>
                      <td className="px-4 py-3 align-top text-muted-foreground">
                        <InlineCode>{value}</InlineCode>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </DocsTable>
              <p>
                The verification name is formed by prefixing{" "}
                <InlineCode>_lieshees-verify.</InlineCode> to the hostname
                exactly as stored by the backend.
              </p>
            </DocsStep>

            <DocsStep number="03" title="Wait for DNS propagation">
              <p>
                Wait for the TXT record to appear at public resolvers. Query the
                record from a machine outside the DNS provider panel.
              </p>
              <CodeBlock label="terminal">{`dig +short TXT _lieshees-verify.app.example.com
# "<token returned by Lieshees>"`}</CodeBlock>
              <p>
                If the answer is empty or still contains an old value, wait for
                the zone TTL or check that the record is saved in the correct
                zone.
              </p>
            </DocsStep>

            <DocsStep number="04" title="Verify the domain in Lieshees">
              <p>
                Open the domain detail panel in the dashboard and select{" "}
                <strong className="font-medium text-foreground">Verify</strong>
                , or call the verification endpoint with an admin session. A
                successful check moves both{" "}
                <InlineCode>status</InlineCode> and{" "}
                <InlineCode>verification_state</InlineCode> to{" "}
                <InlineCode>verified</InlineCode>.
              </p>
              <CodeBlock label="http">{`POST /api/v1/domains/{id}/verify

# Successful response (abridged)
{
  "id": "<domain-id>",
  "hostname": "app.example.com",
  "status": "verified",
  "verification_state": "verified",
  "upstream": "https://origin.example.com"
}`}</CodeBlock>
              <p>
                Dashboard mutations and API mutations authenticated with a
                session cookie require the <InlineCode>X-CSRF-Token</InlineCode>{" "}
                header. Bearer tokens do not require CSRF.
              </p>
            </DocsStep>

            <DocsStep number="05" title="Confirm or change the upstream">
              <p>
                Review the upstream origin before publishing. A domain must
                have a verified state before a policy can be created or
                published. If the origin changes, patch the domain rather than
                creating a duplicate hostname.
              </p>
              <CodeBlock label="http">{`PATCH /api/v1/domains/{id}
Content-Type: application/json

{ "upstream": "https://new-origin.example.com" }`}</CodeBlock>
            </DocsStep>

            <DocsStep number="06" title="Publish a policy to activate the domain">
              <p>
                Verification proves ownership; it does not yet change routing.
                Create and publish an observe or challenge policy so the domain
                becomes active and enters the Guard snapshot.
              </p>
              <p>
                Continue with{" "}
                <Link href="/docs/policies/" className="font-medium text-primary underline-offset-4 hover:underline">
                  Policies and Guard
                </Link>
                .
              </p>
            </DocsStep>
          </DocsStepList>
        </DocsSection>

        <DocsSection
          id="reissue"
          title="Expired or missing token"
          description="Verification tokens expire after 24 hours. Reissue a token for a pending domain and replace the DNS value with the new one."
        >
          <CodeBlock label="http">{`POST /api/v1/domains/{id}/verification

# Returns a new one-time TXT value.
# Save it now; the backend keeps only a hash.`}</CodeBlock>
          <p className="text-sm leading-6 text-muted-foreground">
            After reissuing, update the TXT record at the same{" "}
            <InlineCode>_lieshees-verify.&lt;hostname&gt;</InlineCode> name,
            wait for propagation, and verify again. Do not keep an old token if
            you have replaced it with a new value.
          </p>
        </DocsSection>

        <DocsSection id="states" title="Domain states">
          <DocsTable>
            <thead className="border-b border-border bg-muted/50 text-xs text-muted-foreground">
              <tr>
                <th scope="col" className="px-4 py-3 font-medium">
                  State
                </th>
                <th scope="col" className="px-4 py-3 font-medium">
                  Meaning
                </th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border">
              {[
                ["pending", "Domain exists but DNS ownership is not verified yet."],
                ["verified", "TXT verification passed; policies can be created and published."],
                ["active", "A policy has been published for the domain and the snapshot includes it."],
              ].map(([state, meaning]) => (
                <tr key={state}>
                  <td className="whitespace-nowrap px-4 py-3 align-top">
                    <InlineCode>{state}</InlineCode>
                  </td>
                  <td className="px-4 py-3 align-top text-muted-foreground">
                    {meaning}
                  </td>
                </tr>
              ))}
            </tbody>
          </DocsTable>
        </DocsSection>
      </div>

      <DocsPager previous={previous} next={next} />
    </>
  );
}
