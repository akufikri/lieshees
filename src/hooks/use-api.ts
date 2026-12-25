"use client";

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { apiFetch, errorMessage } from "@/lib/api";
import type { ListResponse } from "@/lib/types";

export interface UseApiResult<T> {
  data: T | null;
  error: string | null;
  loading: boolean;
  refresh: () => void;
}

export function useApi<T>(path: string | null): UseApiResult<T> {
  const [version, setVersion] = useState(0);
  const [state, setState] = useState<{
    data: T | null;
    error: string | null;
    loading: boolean;
  }>({ data: null, error: null, loading: Boolean(path) });
  const lastPathRef = useRef<string | null>(null);

  useEffect(() => {
    if (!path) {
      lastPathRef.current = null;
      setState({ data: null, error: null, loading: false });
      return;
    }

    let cancelled = false;
    const pathChanged = lastPathRef.current !== path;
    lastPathRef.current = path;
    setState((previous) => ({
      data: pathChanged ? null : previous.data,
      error: null,
      loading: true,
    }));

    apiFetch<T>(path)
      .then((data) => {
        if (!cancelled) setState({ data, error: null, loading: false });
      })
      .catch((error: unknown) => {
        if (!cancelled) {
          setState((previous) => ({
            data: previous.data,
            error: errorMessage(error),
            loading: false,
          }));
        }
      });

    return () => {
      cancelled = true;
    };
  }, [path, version]);

  const refresh = useCallback(() => setVersion((value) => value + 1), []);

  return { ...state, refresh };
}

export interface UseCursorListResult<T> {
  items: T[];
  nextCursor: string | null;
  loading: boolean;
  loadingMore: boolean;
  error: string | null;
  refresh: () => void;
  loadMore: () => void;
}

export function useCursorList<T>(
  path: string,
  query = "",
  limit = 100,
): UseCursorListResult<T> {
  const normalizedQuery = useMemo(() => {
    const params = new URLSearchParams(query);
    if (!params.has("limit")) params.set("limit", String(limit));
    return params.toString();
  }, [query, limit]);
  const requestPath = normalizedQuery ? `${path}?${normalizedQuery}` : path;

  const [version, setVersion] = useState(0);
  const [state, setState] = useState<{
    items: T[];
    nextCursor: string | null;
    loading: boolean;
    loadingMore: boolean;
    error: string | null;
  }>({
    items: [],
    nextCursor: null,
    loading: true,
    loadingMore: false,
    error: null,
  });
  const requestIdRef = useRef(0);

  useEffect(() => {
    const requestId = ++requestIdRef.current;
    setState((previous) => ({
      ...previous,
      loading: true,
      loadingMore: false,
      error: null,
    }));

    apiFetch<ListResponse<T>>(requestPath)
      .then((response) => {
        if (requestId !== requestIdRef.current) return;
        setState({
          items: response.items,
          nextCursor: response.next_cursor,
          loading: false,
          loadingMore: false,
          error: null,
        });
      })
      .catch((error: unknown) => {
        if (requestId !== requestIdRef.current) return;
        setState((previous) => ({
          ...previous,
          loading: false,
          loadingMore: false,
          error: errorMessage(error),
        }));
      });

    return () => {
      requestIdRef.current += 1;
    };
  }, [requestPath, version]);

  const refresh = useCallback(() => setVersion((value) => value + 1), []);

  const loadMore = useCallback(() => {
    if (!state.nextCursor || state.loadingMore) return;
    const requestId = requestIdRef.current;
    const cursor = state.nextCursor;
    setState((previous) => ({
      ...previous,
      loadingMore: true,
      error: null,
    }));
    const cursorPath = `${path}?${normalizedQuery}&cursor=${encodeURIComponent(
      cursor,
    )}`;
    apiFetch<ListResponse<T>>(cursorPath)
      .then((response) => {
        if (requestId !== requestIdRef.current) return;
        setState((previous) => ({
          ...previous,
          items: [...previous.items, ...response.items],
          nextCursor: response.next_cursor,
          loadingMore: false,
        }));
      })
      .catch((error: unknown) => {
        if (requestId !== requestIdRef.current) return;
        setState((previous) => ({
          ...previous,
          loadingMore: false,
          error: errorMessage(error),
        }));
      });
  }, [path, normalizedQuery, state.nextCursor, state.loadingMore]);

  return { ...state, refresh, loadMore };
}
