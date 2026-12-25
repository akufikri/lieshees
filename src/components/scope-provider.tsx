"use client";

import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import { useApi } from "@/hooks/use-api";
import type { Domain, ListResponse } from "@/lib/types";

interface ScopeContextValue {
  domains: Domain[];
  domainsLoading: boolean;
  domainsError: string | null;
  refreshDomains: () => void;
  selectedDomainId: string;
  setSelectedDomainId: (id: string) => void;
  selectedDomain: Domain | null;
  domainName: (id: string | null | undefined) => string;
}

const ScopeContext = createContext<ScopeContextValue | null>(null);

export function ScopeProvider({ children }: { children: ReactNode }) {
  const domainsApi = useApi<ListResponse<Domain>>(
    "/api/v1/domains?limit=200",
  );
  const [selectedDomainId, setSelectedDomainId] = useState("all");

  const domains = useMemo(
    () => domainsApi.data?.items ?? [],
    [domainsApi.data],
  );

  useEffect(() => {
    if (
      selectedDomainId !== "all" &&
      domains.length > 0 &&
      !domains.some((domain) => domain.id === selectedDomainId)
    ) {
      setSelectedDomainId("all");
    }
  }, [domains, selectedDomainId]);

  const domainName = useCallback(
    (id: string | null | undefined) => {
      if (!id) return "—";
      return domains.find((domain) => domain.id === id)?.hostname ?? id;
    },
    [domains],
  );

  const selectedDomain =
    selectedDomainId === "all"
      ? null
      : (domains.find((domain) => domain.id === selectedDomainId) ?? null);

  const value = useMemo<ScopeContextValue>(
    () => ({
      domains,
      domainsLoading: domainsApi.loading,
      domainsError: domainsApi.error,
      refreshDomains: domainsApi.refresh,
      selectedDomainId,
      setSelectedDomainId,
      selectedDomain,
      domainName,
    }),
    [
      domains,
      domainsApi.loading,
      domainsApi.error,
      domainsApi.refresh,
      selectedDomainId,
      selectedDomain,
      domainName,
    ],
  );

  return <ScopeContext.Provider value={value}>{children}</ScopeContext.Provider>;
}

export function useScope(): ScopeContextValue {
  const context = useContext(ScopeContext);
  if (!context) {
    throw new Error("useScope must be used inside ScopeProvider.");
  }
  return context;
}
