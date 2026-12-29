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
  title: "Sign in",
  description:
    "First-run credentials, authenticator setup, recovery codes, browser sessions, and API login.",
};

const { previous, next } = docsPager("/docs/login/");

export default function DocsLoginPage() {
  return (
    <>
      <DocsPageHeader
        section="Sign in"
        title="Sign in to the control plane"
        description="The dashboard uses a password plus a second factor: a 6-digit authenticator code or an unused recovery code. The first admin credentials are created during setup and written to a private runtime file."
      />

      <div className="grid gap-10">
        <DocsSection
          id="first-run"
          title="Before you start"
          description="The installer CLI provisions the first admin automatically. If you run the backend directly, create the admin once with the CLI."
        >
          <p>
            The default runtime directory is{" "}
            <InlineCode>~/.lieshees</InlineCode>. Set{" "}
            <InlineCode>LIESHEES_HOME</InlineCode> to use another directory.
            The launcher creates the database, master key, and first admin
            account on its first start.
          </p>
          <CodeBlock label="terminal">{`# Automatic first-run setup
pnpm start
# Dashboard: http://127.0.0.1:8081`}</CodeBlock>
          <p>
            For a manual setup, pipe a password of at least 12 characters into{" "}
            <InlineCode>create-admin</InlineCode>. The TOTP secret and recovery
            codes are shown once; store them securely.
          </p>
          <CodeBlock label="terminal">{`printf '%s\\n' '<password>' \\
  | lieshees-backend create-admin \\
      --config /path/to/backend.json --username admin`}</CodeBlock>
          <DocsCallout tone="warning" title="Keep the bootstrap file private">
            <InlineCode>admin-bootstrap.txt</InlineCode> contains credentials,
            the TOTP secret, and recovery codes. It is written with mode{" "}
            <InlineCode>600</InlineCode>. Do not commit it, paste it into
            tickets, or leave it readable by other accounts.
          </DocsCallout>
        </DocsSection>

        <DocsSection
          id="browser-login"
          title="Step-by-step browser sign-in"
          description="Use these steps for the bundled dashboard or a dashboard served by your deployed backend."
        >
          <DocsStepList>
            <DocsStep number="01" title="Open the dashboard">
              <p>
                Open the backend URL in a browser. A local launcher serves the
                dashboard at{" "}
                <InlineCode>http://127.0.0.1:8081</InlineCode>. A deployed
                instance uses its HTTPS origin, for example{" "}
                <InlineCode>https://lieshees.example.com</InlineCode>.
              </p>
            </DocsStep>

            <DocsStep number="02" title="Read the first-run credentials">
              <p>
                Open <InlineCode>$LIESHEES_HOME/admin-bootstrap.txt</InlineCode>{" "}
                on the server. It contains the username, password, TOTP secret,
                and recovery codes. If you created the admin manually, use the
                values printed by <InlineCode>create-admin</InlineCode>.
              </p>
              <CodeBlock label="terminal">{`cat "$LIESHEES_HOME/admin-bootstrap.txt"
# Username: admin
# Password: <generated or chosen password>
# TOTP secret: <base32 secret>
# Recovery codes: <one-time codes>`}</CodeBlock>
            </DocsStep>

            <DocsStep number="03" title="Enroll the authenticator">
              <p>
                Add the TOTP secret to your authenticator app, or import the
                otpauth URL if one was printed by{" "}
                <InlineCode>create-admin</InlineCode>. Store the recovery codes
                somewhere offline and separate from the server.
              </p>
            </DocsStep>

            <DocsStep number="04" title="Enter the credentials and second factor">
              <p>
                Type the username and password. Keep the{" "}
                <strong className="font-medium text-foreground">
                  Authenticator code
                </strong>{" "}
                tab selected and enter the current 6-digit code from your
                authenticator app, then select{" "}
                <strong className="font-medium text-foreground">Sign in</strong>.
              </p>
              <p>
                If the authenticator is unavailable, select the{" "}
                <strong className="font-medium text-foreground">
                  Recovery code
                </strong>{" "}
                tab instead and enter one unused recovery code. A recovery code
                is consumed after a successful sign-in.
              </p>
            </DocsStep>

            <DocsStep number="05" title="Confirm the session">
              <p>
                A successful sign-in sets an{" "}
                <InlineCode>HttpOnly</InlineCode>,{" "}
                <InlineCode>SameSite=Strict</InlineCode> session cookie and
                returns a CSRF token. The dashboard keeps that token in session
                storage for the current tab and sends it as{" "}
                <InlineCode>X-CSRF-Token</InlineCode> on mutations.
              </p>
              <p>
                Opening a new tab with an existing session cookie may ask you
                to sign in again so the dashboard can obtain a fresh CSRF
                token. A missing CSRF token is not a backend outage.
              </p>
            </DocsStep>

            <DocsStep number="06" title="Sign out when finished">
              <p>
                Use the account menu in the sidebar or header and select{" "}
                <strong className="font-medium text-foreground">Sign out</strong>
                . The backend revokes the session and the dashboard clears the
                stored CSRF token.
              </p>
            </DocsStep>
          </DocsStepList>
        </DocsSection>

        <DocsSection
          id="api-login"
          title="Sign in from the API"
          description="Browser sessions use a cookie plus CSRF token. Automation can use a bearer token created by the backend CLI."
        >
          <p className="text-sm leading-6 text-muted-foreground">
            Sign in with exactly one of <InlineCode>totp_code</InlineCode> or{" "}
            <InlineCode>recovery_code</InlineCode>. A successful login returns
            the user and a CSRF token; keep the session cookie when making
            cookie-authenticated mutations.
          </p>
          <CodeBlock label="http">{`POST /api/v1/auth/login
Content-Type: application/json

{
  "username": "admin",
  "password": "<password>",
  "totp_code": "123456"
}

# Response includes:
# { "user": { ... }, "csrf_token": "...", "expires_at": "..." }`}</CodeBlock>
          <CodeBlock label="terminal">{`# Create a bearer token for automation (optional expiry in days)
lieshees-backend create-token \\
  --config /path/to/backend.json \\
  --username admin \\
  --name local-automation \\
  --expires-in-days 30

# Use it on authorized reads and mutations
curl -H "Authorization: Bearer <token>" \\
  "$LIESHEES_URL/api/v1/summary"`}</CodeBlock>
          <DocsCallout tone="info">
            Bearer tokens can call authorized reads and mutations without a
            CSRF token. HTTP token management in the dashboard is not
            implemented yet; create tokens with the backend CLI.
          </DocsCallout>
        </DocsSection>

        <DocsSection id="troubleshooting" title="Troubleshooting">
          <DocsTable>
            <thead className="border-b border-border bg-muted/50 text-xs text-muted-foreground">
              <tr>
                <th scope="col" className="px-4 py-3 font-medium">
                  Symptom
                </th>
                <th scope="col" className="px-4 py-3 font-medium">
                  What to check
                </th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border">
              {[
                ["Sign-in failed", "Check the username and password, use a fresh 6-digit code, and make sure the code has not already been used."],
                ["CSRF token missing", "The tab has a session cookie but no session-storage token. Sign in again in the current tab."],
                ["Backend unreachable", "Check the backend process and GET /health/ready. The dashboard cannot load data while the API is unreachable."],
                ["Authenticator unavailable", "Use an unused recovery code. Each recovery code is single-use."],
                ["Session expired", "Sign in again to obtain a new cookie and CSRF token."],
              ].map(([symptom, check]) => (
                <tr key={symptom}>
                  <td className="whitespace-nowrap px-4 py-3 align-top font-medium text-foreground">
                    {symptom}
                  </td>
                  <td className="px-4 py-3 align-top text-muted-foreground">
                    {check}
                  </td>
                </tr>
              ))}
            </tbody>
          </DocsTable>
          <p className="text-sm leading-6 text-muted-foreground">
            Need a domain or policy next? Continue with{" "}
            <Link href="/docs/domains/" className="font-medium text-primary underline-offset-4 hover:underline">
              Verify a domain
            </Link>
            .
          </p>
        </DocsSection>
      </div>

      <DocsPager previous={previous} next={next} />
    </>
  );
}
