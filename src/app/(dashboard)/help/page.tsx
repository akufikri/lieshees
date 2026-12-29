import { DetailList } from "@/components/detail-list";
import { Notice } from "@/components/notice";
import { PageHeader } from "@/components/page-header";
import { Panel } from "@/components/panel";
import { TextLink } from "@/components/link-button";

function Kbd({ children }: { children: string }) {
  return (
    <kbd className="rounded border border-border bg-muted px-1.5 py-0.5 font-mono text-[11px] text-foreground">
      {children}
    </kbd>
  );
}

export default function HelpPage() {
  return (
    <>
      <PageHeader />

      <div className="grid gap-[18px] lg:grid-cols-2">
        <Panel title="Keyboard shortcuts">
          <DetailList
            items={[
              {
                label: (
                  <span className="inline-flex items-center gap-1">
                    <Kbd>Ctrl</Kbd> or <Kbd>⌘</Kbd> + <Kbd>K</Kbd>
                  </span>
                ),
                value: "Open dashboard search",
              },
              {
                label: <Kbd>Escape</Kbd>,
                value: "Close dialogs, sheets and menus",
              },
              {
                label: (
                  <span className="inline-flex items-center gap-1">
                    <Kbd>←</Kbd> <Kbd>→</Kbd>
                  </span>
                ),
                value: "Inspect traffic chart points; move in challenge controls and practice dungeon",
              },
              {
                label: (
                  <span className="inline-flex items-center gap-1">
                    <Kbd>↑</Kbd> <Kbd>↓</Kbd>
                  </span>
                ),
                value: "Move in practice dungeon",
              },
              {
                label: <Kbd>Tab</Kbd>,
                value: "Move focus through controls",
              },
            ]}
          />
        </Panel>

        <Panel title="Dashboard behavior">
          <DetailList
            items={[
              ["Domain scope", "Filters pages that support a domain scope selector."],
              ["Tables", "Search, sort, toggle columns, export visible CSV and paginate."],
              ["Detail panels", "Select a row or chevron to open the detail sheet."],
              ["Toasts", "Confirm successful mutations or backend errors."],
              ["Refresh", "Re-fetch the current page data from the backend."],
              ["Mobile navigation", "Open the sidebar through the menu button."],
            ].map(([label, value]) => ({
              label,
              value,
            }))}
          />
        </Panel>

        <Panel title="Live data and unimplemented APIs">
          <div className="grid gap-3 text-sm leading-relaxed text-muted-foreground">
            <p>
              The dashboard does not use mock data. Pages display responses from
              the Rust backend, including empty states when the database has no
              records.
            </p>
            <p>
              Security events and incidents are read-only. Rate limiting shows
              the active login limiter and the disabled traffic-throttling
              status. Decoy environments show recorded sessions. Storage,
              security and settings report live backend values without
              mutation forms. The challenge page shows live server-authoritative
              session metrics; Guard serves the production dungeon interstitial
              with a text-only accessible mode that shares the same server
              endpoints, limits and TTL. The embedded practice dungeon remains
              a clearly labeled client-side sandbox only.
            </p>
            <p>
              See <TextLink href="/docs/">Documentation</TextLink> for endpoint
              shapes and current backend limits.
            </p>
          </div>
        </Panel>

        <Panel title="Authentication and sessions">
          <Notice tone="info">
            Sign-in requires a password plus either a 6-digit authenticator code
            or one unused recovery code. The session cookie is HttpOnly and
            SameSite=Strict.
          </Notice>
          <p className="mt-3 text-sm leading-relaxed text-muted-foreground">
            Mutations require the CSRF token returned at sign-in. Reloading the
            same tab keeps the token in session storage. Opening a new tab with
            an existing cookie may ask you to sign in again so the dashboard
            can obtain a fresh CSRF token.
          </p>
          <p className="mt-3 text-sm leading-relaxed text-muted-foreground">
            Use the account menu in the sidebar or header to sign out. Signing
            out removes the session on the backend and clears the stored token.
          </p>
        </Panel>
      </div>
    </>
  );
}
