import { cn } from "@/lib/utils";

export function Logo({ className }: { className?: string }) {
  return (
    <svg
      viewBox="0 0 36 36"
      aria-hidden="true"
      className={cn("size-8 shrink-0", className)}
    >
      <path
        fill="#176947"
        d="M2 4h7v5h5V3h8v6h5V4h7v16q0 8-16 15Q2 28 2 20Z"
      />
      <path
        fill="#d0f19b"
        d="M12 27V17h3v-3h6v3h3v10h-4v-6h-4v6Z"
      />
    </svg>
  );
}
