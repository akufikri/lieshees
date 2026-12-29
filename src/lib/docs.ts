import {
  BookOpen,
  Braces,
  Globe,
  KeyRound,
  ShieldCheck,
  type LucideIcon,
} from "lucide-react";

export interface DocsNavItem {
  title: string;
  href: string;
  description: string;
  icon: LucideIcon;
}

export interface DocsNavGroup {
  label: string;
  items: DocsNavItem[];
}

export const DOCS_NAV_GROUPS: DocsNavGroup[] = [
  {
    label: "Start",
    items: [
      {
        title: "Overview",
        href: "/docs/",
        description:
          "Run the control plane, understand the pieces, and choose the next guide.",
        icon: BookOpen,
      },
      {
        title: "Sign in",
        href: "/docs/login/",
        description:
          "First-run credentials, authenticator setup, recovery codes, and API sessions.",
        icon: KeyRound,
      },
    ],
  },
  {
    label: "Operate",
    items: [
      {
        title: "Verify a domain",
        href: "/docs/domains/",
        description:
          "Add an upstream, publish the DNS TXT token, and confirm ownership.",
        icon: Globe,
      },
      {
        title: "Policies and Guard",
        href: "/docs/policies/",
        description:
          "Publish observe or challenge policies, run Guard, test a route, and roll back.",
        icon: ShieldCheck,
      },
    ],
  },
  {
    label: "Reference",
    items: [
      {
        title: "API reference",
        href: "/docs/api/",
        description:
          "Authentication, endpoint groups, pagination, errors, and current limits.",
        icon: Braces,
      },
    ],
  },
];

export const DOCS_ITEMS: DocsNavItem[] = DOCS_NAV_GROUPS.flatMap(
  (group) => group.items,
);

export function normalizeDocsPath(pathname: string): string {
  if (!pathname || pathname === "/") return "/";
  return `${pathname.replace(/\/+$/, "")}/`;
}

export function currentDocsItem(pathname: string): DocsNavItem {
  const normalized = normalizeDocsPath(pathname);
  return (
    DOCS_ITEMS.find((item) => item.href === normalized) ?? DOCS_ITEMS[0]
  );
}

export function docsPager(currentHref: string): {
  previous: DocsNavItem | null;
  next: DocsNavItem | null;
} {
  const index = DOCS_ITEMS.findIndex((item) => item.href === currentHref);
  if (index < 0) return { previous: null, next: null };
  return {
    previous: index > 0 ? DOCS_ITEMS[index - 1] : null,
    next: index < DOCS_ITEMS.length - 1 ? DOCS_ITEMS[index + 1] : null,
  };
}
