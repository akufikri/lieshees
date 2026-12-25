import {
  Activity,
  BookOpen,
  Boxes,
  Castle,
  CircleHelp,
  Database,
  Gauge,
  Globe,
  HeartPulse,
  KeyRound,
  LayoutDashboard,
  Layers,
  ScrollText,
  Settings,
  ShieldAlert,
  ShieldCheck,
  type LucideIcon,
} from "lucide-react";

export interface NavItem {
  title: string;
  href: string;
  icon: LucideIcon;
  subtitle: string;
  scope?: boolean;
}

export interface NavGroup {
  label: string;
  items: NavItem[];
}

export const NAV_GROUPS: NavGroup[] = [
  {
    label: "Main",
    items: [
      {
        title: "Overview",
        href: "/",
        icon: LayoutDashboard,
        subtitle:
          "Protected domains, event volume and recent activity across your gateway.",
      },
      {
        title: "Domains",
        href: "/domains",
        icon: Globe,
        subtitle: "Manage origins, DNS ownership verification and protection status.",
        scope: true,
      },
      {
        title: "Traffic",
        href: "/traffic",
        icon: Activity,
        subtitle:
          "Aggregated stored-event volume and recorded gateway decisions from the last 14 days.",
      },
      {
        title: "Security events",
        href: "/events",
        icon: ShieldAlert,
        subtitle: "Recorded security signals, risk values and gateway actions.",
        scope: true,
      },
      {
        title: "Incidents",
        href: "/incidents",
        icon: Layers,
        subtitle: "Review correlated incident records by status and confidence.",
        scope: true,
      },
    ],
  },
  {
    label: "Protection",
    items: [
      {
        title: "Policies",
        href: "/policies",
        icon: ShieldCheck,
        subtitle:
          "Create policy drafts, publish validated snapshots and roll back versions.",
        scope: true,
      },
      {
        title: "Rate limiting",
        href: "/rate-limits",
        icon: Gauge,
        subtitle:
          "Backend login limiter configuration and traffic throttling status.",
      },
      {
        title: "Dungeon challenge",
        href: "/challenge",
        icon: Castle,
        subtitle:
          "Server-authoritative visitor challenge status, live metrics and a separate practice sandbox.",
      },
      {
        title: "Decoy environments",
        href: "/decoy",
        icon: Boxes,
        subtitle: "Recorded decoy session inventory and current backend status.",
        scope: true,
      },
    ],
  },
  {
    label: "System",
    items: [
      {
        title: "System health",
        href: "/system-health",
        icon: HeartPulse,
        subtitle:
          "Backend readiness, database connectivity and snapshot writer status.",
      },
      {
        title: "Storage and retention",
        href: "/storage",
        icon: Database,
        subtitle:
          "SQLite storage usage, snapshot file state and configured retention periods.",
      },
      {
        title: "Security and keys",
        href: "/security",
        icon: KeyRound,
        subtitle:
          "Identity, encrypted secret metadata and API token inventory.",
      },
      {
        title: "Audit logs",
        href: "/audit",
        icon: ScrollText,
        subtitle: "Administrative actions recorded by the backend audit log.",
      },
      {
        title: "Settings",
        href: "/settings",
        icon: Settings,
        subtitle: "Runtime configuration reported by the backend.",
      },
    ],
  },
  {
    label: "Resources",
    items: [
      {
        title: "Documentation",
        href: "/docs",
        icon: BookOpen,
        subtitle: "Backend API, verification flow and operating notes.",
      },
      {
        title: "Help",
        href: "/help",
        icon: CircleHelp,
        subtitle: "Keyboard shortcuts and dashboard guidance.",
      },
    ],
  },
];

export const NAV_ITEMS: NavItem[] = NAV_GROUPS.flatMap((group) => group.items);

export function normalizePath(pathname: string): string {
  if (!pathname || pathname === "/") return "/";
  return pathname.replace(/\/+$/, "") || "/";
}

export function pageForPath(pathname: string): NavItem {
  const normalized = normalizePath(pathname);
  return (
    NAV_ITEMS.find((item) => item.href === normalized) ??
    NAV_ITEMS.find(
      (item) =>
        item.href !== "/" &&
        (normalized === item.href || normalized.startsWith(`${item.href}/`)),
    ) ??
    NAV_ITEMS[0]
  );
}
