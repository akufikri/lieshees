"use client";

import { useEffect, useState } from "react";
import { zodResolver } from "@hookform/resolvers/zod";
import { useForm } from "react-hook-form";
import {
  ExternalLink,
  Pencil,
  RefreshCw,
  ShieldCheck,
} from "lucide-react";
import { CopyButton } from "@/components/copy-button";
import { DetailList } from "@/components/detail-list";
import { Notice } from "@/components/notice";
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
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet";
import { apiFetch, errorMessage } from "@/lib/api";
import { formatDateTime } from "@/lib/format";
import {
  domainCreateSchema,
  type DomainCreateValues,
} from "@/lib/schemas";
import type { Domain } from "@/lib/types";

export function DomainFormDialog({
  open,
  onOpenChange,
  domain,
  onCreated,
  onUpdated,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  domain: Domain | null;
  onCreated: (domain: Domain) => void;
  onUpdated: (domain: Domain) => void;
}) {
  const { toast } = useToast();
  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const form = useForm<DomainCreateValues>({
    resolver: zodResolver(domainCreateSchema),
    defaultValues: { hostname: "", upstream: "" },
  });
  const errors = form.formState.errors;
  const isEdit = Boolean(domain);

  useEffect(() => {
    if (!open) return;
    form.reset({
      hostname: domain?.hostname ?? "",
      upstream: domain?.upstream ?? "",
    });
    setSubmitError(null);
    setSubmitting(false);
  }, [open, domain, form]);

  async function onSubmit(values: DomainCreateValues) {
    setSubmitting(true);
    setSubmitError(null);
    try {
      if (domain) {
        const updated = await apiFetch<Domain>(
          `/api/v1/domains/${domain.id}`,
          {
            method: "PATCH",
            json: { upstream: values.upstream },
          },
        );
        onOpenChange(false);
        toast("Upstream origin updated.");
        onUpdated(updated);
      } else {
        const created = await apiFetch<Domain>("/api/v1/domains", {
          method: "POST",
          json: values,
        });
        onOpenChange(false);
        toast("Domain added. Publish the DNS TXT record to verify it.");
        onCreated(created);
      }
    } catch (error: unknown) {
      setSubmitError(errorMessage(error));
      setSubmitting(false);
    }
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="gap-4 sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>
            {isEdit ? "Edit upstream" : "Add domain"}
          </DialogTitle>
          <DialogDescription>
            {isEdit
              ? "Update the origin that Guard forwards verified traffic to."
              : "Add a hostname and its upstream origin. New domains start pending until DNS ownership is verified."}
          </DialogDescription>
        </DialogHeader>

        <form
          onSubmit={form.handleSubmit(onSubmit)}
          noValidate
          className="grid gap-4"
        >
          <div className="grid gap-1.5">
            <Label htmlFor="domain-hostname">Domain name</Label>
            <Input
              id="domain-hostname"
              readOnly={isEdit}
              autoCapitalize="none"
              spellCheck={false}
              placeholder="app.example"
              className={isEdit ? "bg-muted" : undefined}
              aria-invalid={Boolean(errors.hostname)}
              {...form.register("hostname")}
            />
            {isEdit ? (
              <p className="text-xs text-muted-foreground">
                Hostname cannot be changed after creation.
              </p>
            ) : errors.hostname ? (
              <p className="text-xs text-destructive">
                {errors.hostname.message}
              </p>
            ) : (
              <p className="text-xs text-muted-foreground">
                ASCII hostname only, without scheme, port or path.
              </p>
            )}
          </div>

          <div className="grid gap-1.5">
            <Label htmlFor="domain-upstream">Upstream origin</Label>
            <Input
              id="domain-upstream"
              type="url"
              placeholder="https://origin.example"
              aria-invalid={Boolean(errors.upstream)}
              {...form.register("upstream")}
            />
            {errors.upstream ? (
              <p className="text-xs text-destructive">
                {errors.upstream.message}
              </p>
            ) : (
              <p className="text-xs text-muted-foreground">
                Origin only: no credentials, path, query or fragment.
              </p>
            )}
          </div>

          {!isEdit && (
            <Notice>
              Domain verification and origin protection are required before a
              policy can be published. Changing the upstream does not verify
              ownership automatically.
            </Notice>
          )}

          {submitError && (
            <Alert variant="destructive">
              <AlertTitle>Request failed</AlertTitle>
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
              {isEdit ? "Save upstream" : "Add domain"}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

export function VerificationDialog({
  domain,
  onOpenChange,
}: {
  domain: Domain | null;
  onOpenChange: (open: boolean) => void;
}) {
  if (!domain) return null;
  const verification = domain.verification;
  const value = verification?.value ?? "";

  return (
    <Dialog open onOpenChange={onOpenChange}>
      <DialogContent className="gap-4 sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>Verify domain ownership</DialogTitle>
          <DialogDescription>
            Publish this DNS TXT record, then verify the domain from its detail
            panel.
          </DialogDescription>
        </DialogHeader>

        {verification ? (
          <>
            <Notice>
              The TXT value is returned only when a token is created or
              reissued. Store it now; the backend keeps only a hash.
            </Notice>
            <DetailList
              items={[
                {
                  label: "Domain",
                  value: <code className="text-xs">{domain.hostname}</code>,
                },
                {
                  label: "Record type",
                  value: <code className="text-xs">TXT</code>,
                },
                {
                  label: "Record name",
                  value: (
                    <span className="inline-flex max-w-full items-center gap-1">
                      <code className="break-all text-xs">
                        {verification.name}
                      </code>
                      <CopyButton value={verification.name} label="record name" />
                    </span>
                  ),
                },
                {
                  label: "Record value",
                  value: value ? (
                    <span className="inline-flex max-w-full items-center gap-1">
                      <code className="break-all text-xs">{value}</code>
                      <CopyButton value={value} label="record value" />
                    </span>
                  ) : (
                    <span className="text-xs text-muted-foreground">
                      Not returned by the backend
                    </span>
                  ),
                },
                {
                  label: "Expires",
                  value: formatDateTime(verification.expires_at),
                },
              ]}
            />
          </>
        ) : (
          <Notice tone="warning">
            This domain has no pending verification token to display.
          </Notice>
        )}

        <div className="flex justify-end pt-1">
          <Button onClick={() => onOpenChange(false)}>Done</Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}

export function DomainDetailSheet({
  domain,
  onOpenChange,
  onEdit,
  onChanged,
  onViewEvents,
}: {
  domain: Domain | null;
  onOpenChange: (open: boolean) => void;
  onEdit: (domain: Domain) => void;
  onChanged: (domain: Domain) => void;
  onViewEvents: (domain: Domain) => void;
}) {
  const { toast } = useToast();
  const [pending, setPending] = useState<"verify" | "reissue" | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);

  useEffect(() => {
    setPending(null);
    setActionError(null);
  }, [domain?.id]);

  if (!domain) return null;
  const verified =
    domain.verification_state === "verified" || domain.status === "active";
  const verification = domain.verification;

  async function verifyDomain() {
    if (!domain) return;
    setPending("verify");
    setActionError(null);
    try {
      const updated = await apiFetch<Domain>(
        `/api/v1/domains/${domain.id}/verify`,
        { method: "POST" },
      );
      onChanged(updated);
      toast("Domain ownership verified.");
    } catch (error: unknown) {
      setActionError(errorMessage(error));
    } finally {
      setPending(null);
    }
  }

  async function reissueVerification() {
    if (!domain) return;
    setPending("reissue");
    setActionError(null);
    try {
      const updated = await apiFetch<Domain>(
        `/api/v1/domains/${domain.id}/verification`,
        { method: "POST" },
      );
      onChanged(updated);
      toast("Verification token reissued. Publish the new TXT value.");
    } catch (error: unknown) {
      setActionError(errorMessage(error));
    } finally {
      setPending(null);
    }
  }

  return (
    <Sheet open={Boolean(domain)} onOpenChange={onOpenChange}>
      <SheetContent
        side="right"
        className="w-full gap-0 overflow-y-auto p-0 sm:max-w-[480px]"
      >
        <SheetHeader className="border-b border-border p-5 pr-12">
          <SheetTitle className="text-xl">
            <code className="break-all">{domain.hostname}</code>
          </SheetTitle>
          <SheetDescription>
            Domain identity, origin and DNS ownership verification.
          </SheetDescription>
        </SheetHeader>

        <div className="grid gap-4 p-5">
          {actionError && (
            <Notice tone="error" className="whitespace-pre-wrap">
              {actionError}
            </Notice>
          )}

          <div className="flex flex-wrap gap-2">
            <StatusBadge value={domain.status} />
            <StatusBadge
              value={domain.verification_state}
              label={`Verification: ${domain.verification_state}`}
            />
          </div>

          <DetailList
            className="rounded-[10px] border border-border px-3"
            items={[
              {
                label: "Domain ID",
                value: <code className="break-all text-xs">{domain.id}</code>,
              },
              {
                label: "Upstream",
                value: (
                  <code className="break-all text-xs">{domain.upstream}</code>
                ),
              },
              {
                label: "Created",
                value: formatDateTime(domain.created_at),
              },
              {
                label: "Updated",
                value: formatDateTime(domain.updated_at),
              },
            ]}
          />

          {!verified && (
            <section className="rounded-[10px] border border-border bg-[#f8faf6] p-4">
              <h3 className="text-sm font-semibold">DNS verification</h3>
              <p className="mt-1 text-xs leading-relaxed text-muted-foreground">
                Publish a TXT record at{" "}
                <code className="break-all">
                  _lieshees-verify.{domain.hostname}
                </code>{" "}
                with the token value returned when it was created or reissued.
              </p>
              {verification?.value ? (
                <div className="mt-3 grid gap-2">
                  <div className="flex items-start justify-between gap-2 rounded-lg border border-border bg-white px-3 py-2">
                    <div className="min-w-0">
                      <div className="text-[11px] font-medium text-muted-foreground">
                        TXT value
                      </div>
                      <code className="block break-all text-xs">
                        {verification.value}
                      </code>
                    </div>
                    <CopyButton value={verification.value} label="TXT value" />
                  </div>
                </div>
              ) : (
                <p className="mt-3 text-xs text-muted-foreground">
                  The TXT value is only returned once when a token is created or
                  reissued. Reissue the token if you no longer have it.
                </p>
              )}
              <p className="mt-2 text-xs text-muted-foreground">
                Token expires: {formatDateTime(verification?.expires_at)}
              </p>
            </section>
          )}

          <div className="flex flex-wrap gap-2">
            <Button
              variant="outline"
              onClick={() => {
                onOpenChange(false);
                onEdit(domain);
              }}
            >
              <Pencil />
              Edit upstream
            </Button>
            <Button
              variant="outline"
              onClick={() => {
                onViewEvents(domain);
                onOpenChange(false);
              }}
            >
              <ExternalLink />
              View events
            </Button>
            {!verified && (
              <>
                <Button onClick={verifyDomain} disabled={pending !== null}>
                  {pending === "verify" ? (
                    <RefreshCw className="animate-spin" />
                  ) : (
                    <ShieldCheck />
                  )}
                  Verify DNS now
                </Button>
                <Button
                  variant="outline"
                  onClick={reissueVerification}
                  disabled={pending !== null}
                >
                  {pending === "reissue" ? (
                    <RefreshCw className="animate-spin" />
                  ) : (
                    <RefreshCw />
                  )}
                  Reissue token
                </Button>
              </>
            )}
          </div>
        </div>
      </SheetContent>
    </Sheet>
  );
}
