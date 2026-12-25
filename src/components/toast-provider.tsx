"use client";

import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { CircleCheck, TriangleAlert } from "lucide-react";
import { cn } from "@/lib/utils";

type ToastTone = "success" | "error";

interface ToastState {
  id: number;
  message: string;
  tone: ToastTone;
}

interface ToastContextValue {
  toast: (message: string, tone?: ToastTone) => void;
}

const ToastContext = createContext<ToastContextValue | null>(null);

export function ToastProvider({ children }: { children: ReactNode }) {
  const [current, setCurrent] = useState<ToastState | null>(null);
  const timerRef = useRef<number | null>(null);

  useEffect(
    () => () => {
      window.clearTimeout(timerRef.current ?? undefined);
    },
    [],
  );

  const toast = useCallback((message: string, tone: ToastTone = "success") => {
    window.clearTimeout(timerRef.current ?? undefined);
    setCurrent({ id: Date.now(), message, tone });
    timerRef.current = window.setTimeout(() => setCurrent(null), 3200);
  }, []);

  const value = useMemo(() => ({ toast }), [toast]);

  return (
    <ToastContext.Provider value={value}>
      {children}
      {current && (
        <div
          key={current.id}
          role="status"
          aria-live="polite"
          className={cn(
            "fixed bottom-5 left-1/2 z-[120] flex max-w-[min(92vw,520px)] -translate-x-1/2 items-center gap-2 rounded-[9px] px-4 py-3 text-sm font-medium text-white shadow-lg",
            current.tone === "error" ? "bg-[#7a2a22]" : "bg-[#182e24]",
          )}
        >
          {current.tone === "error" ? (
            <TriangleAlert className="size-4 shrink-0" />
          ) : (
            <CircleCheck className="size-4 shrink-0" />
          )}
          <span className="min-w-0">{current.message}</span>
        </div>
      )}
    </ToastContext.Provider>
  );
}

export function useToast(): ToastContextValue {
  const context = useContext(ToastContext);
  if (!context) {
    throw new Error("useToast must be used inside ToastProvider.");
  }
  return context;
}
