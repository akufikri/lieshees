"use client";

import { useRouter } from "next/navigation";
import { Globe, Layers } from "lucide-react";
import { useScope } from "@/components/scope-provider";
import {
  Command,
  CommandDialog,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
  CommandSeparator,
} from "@/components/ui/command";
import { useApi } from "@/hooks/use-api";
import { formatRelative, humanize } from "@/lib/format";
import { NAV_ITEMS } from "@/lib/nav";
import type { IncidentItem, ListResponse } from "@/lib/types";

export function GlobalSearchDialog({
  open,
  onOpenChange,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const router = useRouter();
  const { domains, setSelectedDomainId } = useScope();
  const incidents = useApi<ListResponse<IncidentItem>>(
    open ? "/api/v1/incidents?limit=50" : null,
  );
  const incidentItems = incidents.data?.items ?? [];

  function select(action: () => void) {
    onOpenChange(false);
    action();
  }

  return (
    <CommandDialog
      open={open}
      onOpenChange={onOpenChange}
      title="Search dashboard"
      description="Find a page, domain or incident"
      className="sm:max-w-lg"
    >
      <Command>
        <CommandInput placeholder="Find a page, domain or incident…" />
        <CommandList>
          <CommandEmpty>No matches.</CommandEmpty>
          <CommandGroup heading="Pages">
            {NAV_ITEMS.map((item) => {
              const Icon = item.icon;
              return (
                <CommandItem
                  key={item.href}
                  value={`${item.title} ${item.subtitle}`}
                  onSelect={() => select(() => router.push(item.href))}
                >
                  <Icon />
                  <span>{item.title}</span>
                </CommandItem>
              );
            })}
          </CommandGroup>
          {domains.length > 0 && (
            <>
              <CommandSeparator />
              <CommandGroup heading="Domains">
                {domains.slice(0, 50).map((domain) => (
                  <CommandItem
                    key={domain.id}
                    value={`domain ${domain.hostname} ${domain.upstream} ${domain.status}`}
                    onSelect={() =>
                      select(() => {
                        setSelectedDomainId(domain.id);
                        router.push("/domains");
                      })
                    }
                  >
                    <Globe />
                    <span>{domain.hostname}</span>
                    <span className="ml-auto text-xs text-muted-foreground">
                      {humanize(domain.status)}
                    </span>
                  </CommandItem>
                ))}
              </CommandGroup>
            </>
          )}
          {incidentItems.length > 0 && (
            <>
              <CommandSeparator />
              <CommandGroup heading="Incidents">
                {incidentItems.map((incident) => (
                  <CommandItem
                    key={incident.id}
                    value={`incident ${incident.id} ${
                      incident.summary ?? ""
                    } ${incident.status}`}
                    onSelect={() => select(() => router.push("/incidents"))}
                  >
                    <Layers />
                    <span className="truncate">
                      {incident.summary ?? incident.id}
                    </span>
                    <span className="ml-auto shrink-0 text-xs text-muted-foreground">
                      {formatRelative(incident.opened_at)}
                    </span>
                  </CommandItem>
                ))}
              </CommandGroup>
            </>
          )}
        </CommandList>
      </Command>
    </CommandDialog>
  );
}
