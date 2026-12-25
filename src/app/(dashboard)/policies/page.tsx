"use client";

import { useEffect, useMemo, useState } from "react";
import { zodResolver } from "@hookform/resolvers/zod";
import { Controller, useForm } from "react-hook-form";
import type { ColumnDef } from "@tanstack/react-table";
import {
  ChevronRight,
  Plus,
  RefreshCw,
} from "lucide-react";
import { ButtonLink } from "@/components/link-button";
import { DataTable } from "@/components/data-table";
import { DetailList } from "@/components/detail-list";
import { ErrorState } from "@/components/error-state";
import { Notice } from "@/components/notice";
import { PageHeader } from "@/components/page-header";
import { PageSkeleton } from "@/components/page-skeleton";
import { Panel } from "@/components/panel";
import { RefreshButton } from "@/components/refresh-button";
import { useScope } from "@/components/scope-provider";
import { StatusBadge } from "@/components/status-badge";
import { useToast } from "@/components/toast-provider";
import {
  Alert,
  AlertDescription,
  AlertTitle,
} from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet";
import { useCursorList } from "@/hooks/use-api";
import { apiFetch, buildQuery, errorMessage } from "@/lib/api";
import {
  formatDateTime,
  formatJson,
  formatRelative,
  humanize,
} from "@/lib/format";
import {
  parsePolicyPaths,
  policyCreateSchema,
  type PolicyCreateValues,
} from "@/lib/schemas";
import type {
  Domain,
  Policy,
  PolicyActionResponse,
} from "@/lib/types";

const STATE_ITEMS: Record<string, string> = {
  all: "All states",
  draft: "Draft",
  published: "Published",
  superseded: "Superseded",
};

function PolicyCreateDialog({
  open,
  onOpenChange,
  eligibleDomains,
  defaultDomainId,
  onCreated,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  eligibleDomains: Domain[];
  defaultDomainId: string;
  onCreated: () => void;
}) {
  const { toast } = useToast();
  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const form = useForm<PolicyCreateValues>({
    resolver: zodResolver(policyCreateSchema),
    defaultValues: {
      domain_id: "",
      mode: "observe",
      trigger: "managed",
      paths: "/protected/*",
      risk_threshold: "",
      difficulty: "standard",
      variant: "auto",
    },
  });
  const mode = form.watch("mode");

  useEffect(() => {
    if (!open) return;
    form.reset({
      domain_id: defaultDomainId || eligibleDomains[0]?.id || "",
      mode: "observe",
      trigger: "managed",
      paths: "/protected/*",
      risk_threshold: "",
      difficulty: "standard",
      variant: "auto",
    });
    setSubmitError(null);
    setSubmitting(false);
  }, [open, defaultDomainId, eligibleDomains, form]);

  const domainItems = useMemo<Record<string, string>>(
    () =>
      Object.fromEntries(
        eligibleDomains.map((domain) => [domain.id, domain.hostname]),
      ),
    [eligibleDomains],
  );

  async function onSubmit(values: PolicyCreateValues) {
    setSubmitting(true);
    setSubmitError(null);
    try {
      const threshold = values.risk_threshold.trim();
      const document =
        values.mode === "observe"
          ? { mode: "observe" }
          : {
              mode: "challenge",
              challenge: {
                trigger: values.trigger,
                paths: parsePolicyPaths(values.paths),
                ...(threshold !== ""
                  ? { risk_threshold: Number(threshold) }
                  : {}),
                difficulty: values.difficulty,
                ...(values.variant !== "auto"
                  ? { variant: Number(values.variant) }
                  : {}),
              },
            };
      const created = await apiFetch<Policy>("/api/v1/policies", {
        method: "POST",
        json: {
          domain_id: values.domain_id,
          document,
        },
      });
      onOpenChange(false);
      toast(`Policy draft v${created.version} created.`);
      onCreated();
    } catch (error: unknown) {
      setSubmitError(errorMessage(error));
      setSubmitting(false);
    }
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-h-[90vh] gap-4 overflow-y-auto sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>Create policy</DialogTitle>
          <DialogDescription>
            Create a draft policy version for a verified domain.
          </DialogDescription>
        </DialogHeader>

        {eligibleDomains.length === 0 ? (
          <>
            <Notice>
              No verified domains are available. Add a domain and complete DNS
              verification before creating a policy.
            </Notice>
            <div className="flex justify-end gap-2">
              <Button variant="outline" onClick={() => onOpenChange(false)}>
                Close
              </Button>
              <ButtonLink href="/domains" variant="default">
                Manage domains
              </ButtonLink>
            </div>
          </>
        ) : (
          <form
            onSubmit={form.handleSubmit(onSubmit)}
            noValidate
            className="grid gap-4"
          >
            <div className="grid gap-1.5">
              <Label htmlFor="policy-domain">Domain</Label>
              <Controller
                control={form.control}
                name="domain_id"
                render={({ field }) => (
                  <Select
                    items={domainItems}
                    value={field.value}
                    onValueChange={(value) => {
                      if (typeof value === "string") field.onChange(value);
                    }}
                  >
                    <SelectTrigger
                      id="policy-domain"
                      className="w-full"
                      aria-invalid={Boolean(form.formState.errors.domain_id)}
                    >
                      <SelectValue placeholder="Select a verified domain" />
                    </SelectTrigger>
                    <SelectContent>
                      {eligibleDomains.map((domain) => (
                        <SelectItem key={domain.id} value={domain.id}>
                          {domain.hostname}
                        </SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                )}
              />
              {form.formState.errors.domain_id && (
                <p className="text-xs text-destructive">
                  {form.formState.errors.domain_id.message}
                </p>
              )}
            </div>

            <div className="grid gap-1.5">
              <Label htmlFor="policy-mode">Policy document mode</Label>
              <Controller
                control={form.control}
                name="mode"
                render={({ field }) => (
                  <Select
                    items={{
                      observe: "Observe only",
                      challenge: "Challenge matching requests",
                    }}
                    value={field.value}
                    onValueChange={(value) => {
                      if (typeof value === "string") field.onChange(value);
                    }}
                  >
                    <SelectTrigger id="policy-mode" className="w-full">
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectItem value="observe">Observe only</SelectItem>
                      <SelectItem value="challenge">
                        Challenge matching requests
                      </SelectItem>
                    </SelectContent>
                  </Select>
                )}
              />
              <p className="text-xs text-muted-foreground">
                Observe keeps Guard pass-through unchanged. Challenge serves the
                server-authoritative dungeon when the route rule and optional
                risk threshold match.
              </p>
            </div>

            {mode === "challenge" && (
              <div className="grid gap-4 rounded-lg border border-border bg-muted/30 p-3">
                <div className="grid gap-1.5">
                  <Label htmlFor="policy-trigger">Trigger mode</Label>
                  <Controller
                    control={form.control}
                    name="trigger"
                    render={({ field }) => (
                      <Select
                        items={{
                          managed: "Managed (route + risk threshold)",
                          always: "Always (any matching route)",
                        }}
                        value={field.value}
                        onValueChange={(value) => {
                          if (typeof value === "string") field.onChange(value);
                        }}
                      >
                        <SelectTrigger id="policy-trigger" className="w-full">
                          <SelectValue />
                        </SelectTrigger>
                        <SelectContent>
                          <SelectItem value="managed">
                            Managed (route + risk threshold)
                          </SelectItem>
                          <SelectItem value="always">
                            Always (any matching route)
                          </SelectItem>
                        </SelectContent>
                      </Select>
                    )}
                  />
                  <p className="text-xs text-muted-foreground">
                    Managed compares request traits against the optional
                    threshold; blank threshold triggers on any matching route.
                  </p>
                </div>

                <div className="grid gap-1.5">
                  <Label htmlFor="policy-paths">
                    Route scopes (comma-separated)
                  </Label>
                  <Input
                    id="policy-paths"
                    placeholder="/protected/*, /account/settings"
                    aria-invalid={Boolean(form.formState.errors.paths)}
                    {...form.register("paths")}
                  />
                  {form.formState.errors.paths ? (
                    <p className="text-xs text-destructive">
                      {form.formState.errors.paths.message}
                    </p>
                  ) : (
                    <p className="text-xs text-muted-foreground">
                      Absolute path patterns with a single <code>*</code>{" "}
                      wildcard; static assets are exempt by default.
                    </p>
                  )}
                </div>

                <div className="grid gap-1.5">
                  <Label htmlFor="policy-risk">
                    Static risk threshold (optional)
                  </Label>
                  <Input
                    id="policy-risk"
                    type="number"
                    min={0}
                    max={1}
                    step={0.05}
                    placeholder="Blank = trigger on path match; e.g. 0.5"
                    aria-invalid={Boolean(form.formState.errors.risk_threshold)}
                    {...form.register("risk_threshold")}
                  />
                  {form.formState.errors.risk_threshold && (
                    <p className="text-xs text-destructive">
                      {form.formState.errors.risk_threshold.message}
                    </p>
                  )}
                  <p className="text-xs text-muted-foreground">
                    Bounded static request traits only: non-GET/HEAD methods
                    contribute 0.4, missing Accept or User-Agent 0.3 each. Clean
                    browser GET traffic scores 0.
                  </p>
                </div>

                <div className="grid gap-3 sm:grid-cols-2">
                  <div className="grid gap-1.5">
                    <Label htmlFor="policy-difficulty">Difficulty</Label>
                    <Controller
                      control={form.control}
                      name="difficulty"
                      render={({ field }) => (
                        <Select
                          items={{ easy: "Easy", standard: "Standard" }}
                          value={field.value}
                          onValueChange={(value) => {
                            if (typeof value === "string") field.onChange(value);
                          }}
                        >
                          <SelectTrigger id="policy-difficulty" className="w-full">
                            <SelectValue />
                          </SelectTrigger>
                          <SelectContent>
                            <SelectItem value="easy">Easy</SelectItem>
                            <SelectItem value="standard">Standard</SelectItem>
                          </SelectContent>
                        </Select>
                      )}
                    />
                  </div>
                  <div className="grid gap-1.5">
                    <Label htmlFor="policy-variant">Variant</Label>
                    <Controller
                      control={form.control}
                      name="variant"
                      render={({ field }) => (
                        <Select
                          items={{
                            auto: "Auto",
                            "0": "0",
                            "1": "1",
                            "2": "2",
                            "3": "3",
                            "4": "4",
                            "5": "5",
                            "6": "6",
                            "7": "7 (rune gate)",
                          }}
                          value={field.value}
                          onValueChange={(value) => {
                            if (typeof value === "string") field.onChange(value);
                          }}
                        >
                          <SelectTrigger id="policy-variant" className="w-full">
                            <SelectValue />
                          </SelectTrigger>
                          <SelectContent>
                            <SelectItem value="auto">Auto</SelectItem>
                            {["0", "1", "2", "3", "4", "5", "6"].map((value) => (
                              <SelectItem key={value} value={value}>
                                {value}
                              </SelectItem>
                            ))}
                            <SelectItem value="7">7 (rune gate)</SelectItem>
                          </SelectContent>
                        </Select>
                      )}
                    />
                  </div>
                </div>
              </div>
            )}

            {submitError && (
              <Alert variant="destructive">
                <AlertTitle>Could not create policy</AlertTitle>
                <AlertDescription>{submitError}</AlertDescription>
              </Alert>
            )}

            <div className="flex flex-col-reverse gap-2 pt-1 sm:flex-row sm:justify-end">
              <Button
                type="button"
                variant="outline"
                onClick={() => onOpenChange(false)}
                disabled={submitting}
              >
                Cancel
              </Button>
              <Button type="submit" disabled={submitting}>
                {submitting && <RefreshCw className="animate-spin" />}
                Save draft
              </Button>
            </div>
          </form>
        )}
      </DialogContent>
    </Dialog>
  );
}

function PolicyDetailSheet({
  policy,
  onOpenChange,
  onAction,
}: {
  policy: Policy | null;
  onOpenChange: (open: boolean) => void;
  onAction: (policy: Policy, action: "publish" | "rollback") => void;
}) {
  const { domainName } = useScope();
  if (!policy) return null;

  return (
    <Sheet open={Boolean(policy)} onOpenChange={onOpenChange}>
      <SheetContent
        side="right"
        className="w-full gap-0 overflow-y-auto p-0 sm:max-w-[480px]"
      >
        <SheetHeader className="border-b border-border p-5 pr-12">
          <SheetTitle className="text-xl">
            Policy version {policy.version}
          </SheetTitle>
          <SheetDescription>
            Policy document, state and publication timestamps.
          </SheetDescription>
        </SheetHeader>
        <div className="grid gap-4 p-5">
          <div className="flex flex-wrap gap-2">
            <StatusBadge value={policy.state} />
            <code className="rounded-md bg-muted px-2 py-0.5 text-xs">
              {domainName(policy.domain_id)}
            </code>
          </div>

          <DetailList
            className="rounded-[10px] border border-border px-3"
            items={[
              {
                label: "Policy ID",
                value: <code className="break-all text-xs">{policy.id}</code>,
              },
              {
                label: "Domain",
                value: (
                  <code className="text-xs">{domainName(policy.domain_id)}</code>
                ),
              },
              {
                label: "Version",
                value: <code className="text-xs">v{policy.version}</code>,
              },
              {
                label: "State",
                value: humanize(policy.state),
              },
              {
                label: "Created by",
                value: policy.created_by ? (
                  <code className="text-xs">{policy.created_by}</code>
                ) : (
                  "—"
                ),
              },
              {
                label: "Created",
                value: formatDateTime(policy.created_at),
              },
              {
                label: "Updated",
                value: formatDateTime(policy.updated_at),
              },
              {
                label: "Published",
                value: formatDateTime(policy.published_at),
              },
            ]}
          />

          <div>
            <h3 className="mb-2 text-sm font-semibold">Policy document</h3>
            <pre className="max-h-72 overflow-auto whitespace-pre-wrap break-all rounded-[10px] border border-border bg-[#f8faf6] p-3 font-mono text-xs">
              {formatJson(policy.document)}
            </pre>
          </div>

          {policy.state === "draft" && (
            <Notice>
              Publishing this draft supersedes the current published version for
              the domain and rewrites the Guard policy snapshot.
            </Notice>
          )}
          {policy.state === "superseded" && (
            <Notice>
              Rolling back restores this version as published and supersedes the
              current published version.
            </Notice>
          )}

          {(policy.state === "draft" || policy.state === "superseded") && (
            <div className="flex flex-wrap gap-2">
              <Button
                onClick={() => {
                  onOpenChange(false);
                  onAction(
                    policy,
                    policy.state === "draft" ? "publish" : "rollback",
                  );
                }}
              >
                {policy.state === "draft"
                  ? "Publish version"
                  : "Roll back to version"}
              </Button>
            </div>
          )}
        </div>
      </SheetContent>
    </Sheet>
  );
}

interface PendingAction {
  policy: Policy;
  action: "publish" | "rollback";
}

export default function PoliciesPage() {
  const { domains, selectedDomainId, domainName } = useScope();
  const [stateFilter, setStateFilter] = useState("all");
  const query = buildQuery({
    domain_id: selectedDomainId === "all" ? undefined : selectedDomainId,
    state: stateFilter === "all" ? undefined : stateFilter,
  });
  const list = useCursorList<Policy>("/api/v1/policies", query);
  const [createOpen, setCreateOpen] = useState(false);
  const [detailPolicy, setDetailPolicy] = useState<Policy | null>(null);
  const [pendingAction, setPendingAction] = useState<PendingAction | null>(
    null,
  );
  const [actionPending, setActionPending] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const { toast } = useToast();

  const eligibleDomains = useMemo(
    () =>
      domains.filter(
        (domain) =>
          domain.verification_state === "verified" ||
          domain.status === "active",
      ),
    [domains],
  );
  const defaultDomainId = useMemo(() => {
    if (
      selectedDomainId !== "all" &&
      eligibleDomains.some((domain) => domain.id === selectedDomainId)
    ) {
      return selectedDomainId;
    }
    return eligibleDomains[0]?.id ?? "";
  }, [eligibleDomains, selectedDomainId]);

  async function executeAction() {
    if (!pendingAction) return;
    setActionPending(true);
    setActionError(null);
    try {
      const response = await apiFetch<PolicyActionResponse>(
        `/api/v1/policies/${pendingAction.policy.id}/${pendingAction.action}`,
        { method: "POST" },
      );
      const message =
        pendingAction.action === "publish"
          ? `Policy v${response.version} published. Snapshot v${response.snapshot_version}.`
          : `Rolled back to policy v${response.version}. Snapshot v${response.snapshot_version}.`;
      setPendingAction(null);
      setDetailPolicy(null);
      toast(message);
      list.refresh();
    } catch (error: unknown) {
      setActionError(errorMessage(error));
    } finally {
      setActionPending(false);
    }
  }

  const columns: ColumnDef<Policy>[] = [
    {
      accessorKey: "version",
      header: "Version",
      cell: ({ row }) => (
        <code className="text-xs">v{row.original.version}</code>
      ),
    },
    {
      id: "domain",
      header: "Domain",
      cell: ({ row }) => (
        <code className="text-xs">{domainName(row.original.domain_id)}</code>
      ),
    },
    {
      accessorKey: "state",
      header: "State",
      cell: ({ row }) => <StatusBadge value={row.original.state} />,
    },
    {
      id: "mode",
      header: "Mode",
      cell: ({ row }) => {
        const mode = row.original.document.mode;
        return (
          <code className="text-xs">
            {typeof mode === "string" ? mode : "—"}
          </code>
        );
      },
    },
    {
      accessorKey: "updated_at",
      header: "Updated",
      cell: ({ row }) => (
        <span title={formatDateTime(row.original.updated_at)}>
          {formatRelative(row.original.updated_at)}
        </span>
      ),
    },
    {
      id: "actions",
      header: "",
      enableSorting: false,
      enableHiding: false,
      cell: ({ row }) => {
        const policy = row.original;
        return (
          <div className="flex items-center justify-end gap-1.5">
            {policy.state === "draft" && (
              <Button
                variant="outline"
                size="sm"
                onClick={() =>
                  setPendingAction({ policy, action: "publish" })
                }
              >
                Publish
              </Button>
            )}
            {policy.state === "superseded" && (
              <Button
                variant="outline"
                size="sm"
                onClick={() =>
                  setPendingAction({ policy, action: "rollback" })
                }
              >
                Rollback
              </Button>
            )}
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label={`Review policy version ${policy.version}`}
              onClick={() => setDetailPolicy(policy)}
            >
              <ChevronRight />
            </Button>
          </div>
        );
      },
    },
  ];

  const actions = (
    <>
      <RefreshButton onClick={list.refresh} loading={list.loading} />
      <Button onClick={() => setCreateOpen(true)}>
        <Plus />
        Create policy
      </Button>
    </>
  );

  if (list.loading && list.items.length === 0) {
    return (
      <>
        <PageHeader actions={actions} />
        <PageSkeleton />
        <PolicyCreateDialog
          open={createOpen}
          onOpenChange={setCreateOpen}
          eligibleDomains={eligibleDomains}
          defaultDomainId={defaultDomainId}
          onCreated={list.refresh}
        />
      </>
    );
  }

  if (list.error && list.items.length === 0) {
    return (
      <>
        <PageHeader actions={actions} />
        <ErrorState message={list.error} onRetry={list.refresh} />
        <PolicyCreateDialog
          open={createOpen}
          onOpenChange={setCreateOpen}
          eligibleDomains={eligibleDomains}
          defaultDomainId={defaultDomainId}
          onCreated={list.refresh}
        />
      </>
    );
  }

  return (
    <>
      <PageHeader actions={actions} />

      <div className="grid gap-[18px]">
        <Notice tone="info">
          Publishing changes the active Guard policy snapshot. Policies support{" "}
          <code>observe</code> or rule-triggered <code>challenge</code> modes;
          challenge rules include route scopes, trigger mode, optional static
          risk threshold, difficulty and variant.
        </Notice>

        <Panel contentClassName="p-0">
          <DataTable
            columns={columns}
            data={list.items}
            searchPlaceholder="Search policies by version, domain, state or mode…"
            emptyMessage={
              stateFilter === "all" && selectedDomainId === "all"
                ? "No policy versions yet. Create a draft for a verified domain."
                : "No policy versions match the current scope and state filter."
            }
            exportFilename="lieshees-policies.csv"
            toolbar={
              <Select
                items={STATE_ITEMS}
                value={stateFilter}
                onValueChange={(value) => {
                  if (typeof value === "string") setStateFilter(value);
                }}
              >
                <SelectTrigger
                  size="sm"
                  aria-label="Filter by policy state"
                  className="h-8 w-[145px]"
                >
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {Object.entries(STATE_ITEMS).map(([value, label]) => (
                    <SelectItem key={value} value={value}>
                      {label}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            }
            loading={list.loading}
            hasMore={Boolean(list.nextCursor)}
            onLoadMore={list.loadMore}
            loadingMore={list.loadingMore}
            onRowClick={(policy) => setDetailPolicy(policy)}
          />
        </Panel>

        {list.error && (
          <ErrorState message={list.error} onRetry={list.refresh} />
        )}
      </div>

      <PolicyCreateDialog
        open={createOpen}
        onOpenChange={setCreateOpen}
        eligibleDomains={eligibleDomains}
        defaultDomainId={defaultDomainId}
        onCreated={list.refresh}
      />

      <PolicyDetailSheet
        policy={detailPolicy}
        onOpenChange={(open) => {
          if (!open) setDetailPolicy(null);
        }}
        onAction={(policy, action) =>
          setPendingAction({ policy, action })
        }
      />

      <Dialog
        open={Boolean(pendingAction)}
        onOpenChange={(open) => {
          if (!open && !actionPending) {
            setPendingAction(null);
            setActionError(null);
          }
        }}
      >
        <DialogContent className="gap-4 sm:max-w-md">
          <DialogHeader>
            <DialogTitle>
              {pendingAction?.action === "publish"
                ? `Publish policy v${pendingAction?.policy.version}?`
                : `Roll back to policy v${pendingAction?.policy.version}?`}
            </DialogTitle>
            <DialogDescription>
              {pendingAction
                ? `Domain: ${domainName(pendingAction.policy.domain_id)}`
                : ""}
            </DialogDescription>
          </DialogHeader>

          {pendingAction?.action === "publish" ? (
            <Notice>
              Publishing promotes this draft to the active policy for the
              domain and rewrites the Guard policy snapshot.
            </Notice>
          ) : (
            <Notice>
              Rolling back restores this superseded version as published and
              supersedes the currently published version.
            </Notice>
          )}

          {actionError && (
            <Alert variant="destructive">
              <AlertTitle>Action failed</AlertTitle>
              <AlertDescription>{actionError}</AlertDescription>
            </Alert>
          )}

          <div className="flex flex-col-reverse gap-2 pt-1 sm:flex-row sm:justify-end">
            <Button
              variant="outline"
              onClick={() => {
                setPendingAction(null);
                setActionError(null);
              }}
              disabled={actionPending}
            >
              Cancel
            </Button>
            <Button onClick={executeAction} disabled={actionPending}>
              {actionPending && <RefreshCw className="animate-spin" />}
              {pendingAction?.action === "publish"
                ? "Publish policy"
                : "Roll back"}
            </Button>
          </div>
        </DialogContent>
      </Dialog>
    </>
  );
}
