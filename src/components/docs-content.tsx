import type { ReactNode } from "react";
import Link from "next/link";
import {
  ArrowLeft,
  ArrowRight,
  Info,
  TriangleAlert,
} from "lucide-react";
import type { DocsNavItem } from "@/lib/docs";
import { cn } from "@/lib/utils";

export function DocsPageHeader({
  section,
  title,
  description,
}: {
  section?: string;
  title: string;
  description: ReactNode;
}) {
  return (
    <header className="mb-10">
      {section && (
        <nav
          aria-label="Breadcrumb"
          className="mb-3 flex items-center gap-1.5 text-xs text-muted-foreground"
        >
          <Link
            href="/docs/"
            className="rounded transition-colors hover:text-foreground focus-visible:outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
          >
            Documentation
          </Link>
          <span aria-hidden="true">/</span>
          <span>{section}</span>
        </nav>
      )}
      <h1 className="text-[32px] font-medium leading-[1.18] tracking-[-0.025em] text-foreground sm:text-[38px]">
        {title}
      </h1>
      <p className="mt-3 max-w-[68ch] text-[15px] leading-7 text-muted-foreground">
        {description}
      </p>
    </header>
  );
}

export function DocsSection({
  id,
  title,
  description,
  children,
}: {
  id?: string;
  title: string;
  description?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section id={id} className="scroll-mt-24">
      <h2 className="text-[22px] font-medium leading-snug tracking-[-0.02em] text-foreground">
        {title}
      </h2>
      {description && (
        <p className="mt-2 max-w-[68ch] text-sm leading-6 text-muted-foreground">
          {description}
        </p>
      )}
      <div className="mt-4 grid gap-4 text-[15px] leading-7 text-foreground/90">
        {children}
      </div>
    </section>
  );
}

export function DocsStepList({ children }: { children: ReactNode }) {
  return <div className="grid gap-6">{children}</div>;
}

export function DocsStep({
  number,
  title,
  children,
}: {
  number: string;
  title: string;
  children: ReactNode;
}) {
  return (
    <div className="grid grid-cols-[28px_minmax(0,1fr)] gap-4">
      <span className="pt-0.5 font-mono text-xs font-medium leading-6 text-primary">
        {number}
      </span>
      <div className="min-w-0">
        <h3 className="text-[15px] font-medium leading-6 text-foreground">
          {title}
        </h3>
        <div className="mt-1.5 grid gap-3 text-sm leading-6 text-muted-foreground">
          {children}
        </div>
      </div>
    </div>
  );
}

export function InlineCode({ children }: { children: ReactNode }) {
  return (
    <code className="rounded-md bg-muted px-1.5 py-0.5 font-mono text-[0.85em] text-foreground">
      {children}
    </code>
  );
}

export function CodeBlock({
  label,
  children,
}: {
  label?: string;
  children: string;
}) {
  return (
    <div className="overflow-hidden rounded-xl border border-border bg-[#f8faf6]">
      {label && (
        <div className="flex items-center justify-between border-b border-border px-4 py-2">
          <span className="font-mono text-[11px] leading-4 text-muted-foreground">
            {label}
          </span>
        </div>
      )}
      <pre className="overflow-x-auto p-4 font-mono text-[12px] leading-6 text-foreground">
        <code>{children}</code>
      </pre>
    </div>
  );
}

export function DocsCallout({
  tone = "info",
  title,
  children,
}: {
  tone?: "info" | "warning";
  title?: string;
  children: ReactNode;
}) {
  const warning = tone === "warning";
  const Icon = warning ? TriangleAlert : Info;
  return (
    <div
      className={cn(
        "flex items-start gap-3 rounded-xl border px-4 py-3.5 text-sm leading-6",
        warning
          ? "border-[#e9dcb7] bg-[#fff8e8] text-[#704913]"
          : "border-border bg-card text-foreground",
      )}
    >
      <Icon className="mt-1 size-4 shrink-0" strokeWidth={1.5} />
      <div className="min-w-0 flex-1">
        {title && <p className="font-medium leading-6">{title}</p>}
        <div className={cn("text-sm leading-6", !warning && "text-muted-foreground")}>
          {children}
        </div>
      </div>
    </div>
  );
}

export function DocsTable({ children }: { children: ReactNode }) {
  return (
    <div className="overflow-x-auto rounded-xl border border-border bg-card">
      <table className="w-full min-w-[640px] border-collapse text-left text-sm">
        {children}
      </table>
    </div>
  );
}

export function DocsPager({
  previous,
  next,
}: {
  previous: DocsNavItem | null;
  next: DocsNavItem | null;
}) {
  if (!previous && !next) return null;
  return (
    <nav
      aria-label="Guide pages"
      className="mt-12 grid gap-3 border-t border-border pt-6 sm:grid-cols-2"
    >
      {previous ? (
        <Link
          href={previous.href}
          className="group flex flex-col gap-1 rounded-xl border border-border bg-card p-4 transition-colors hover:border-primary/30 hover:bg-[#f8faf6] focus-visible:outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
        >
          <span className="inline-flex items-center gap-1.5 text-xs text-muted-foreground">
            <ArrowLeft className="size-3.5" strokeWidth={1.5} />
            Previous
          </span>
          <span className="text-sm font-medium text-foreground">
            {previous.title}
          </span>
        </Link>
      ) : (
        <span className="hidden sm:block" />
      )}
      {next && (
        <Link
          href={next.href}
          className="group flex flex-col gap-1 rounded-xl border border-border bg-card p-4 text-right transition-colors hover:border-primary/30 hover:bg-[#f8faf6] focus-visible:outline-none focus-visible:ring-3 focus-visible:ring-ring/50 sm:col-start-2"
        >
          <span className="inline-flex items-center justify-end gap-1.5 text-xs text-muted-foreground">
            Next
            <ArrowRight className="size-3.5" strokeWidth={1.5} />
          </span>
          <span className="text-sm font-medium text-foreground">
            {next.title}
          </span>
        </Link>
      )}
    </nav>
  );
}
