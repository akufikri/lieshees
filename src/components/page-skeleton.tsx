import { Skeleton } from "@/components/ui/skeleton";

export function PageSkeleton() {
  return (
    <div className="grid gap-[18px]">
      <div className="grid grid-cols-2 gap-px overflow-hidden rounded-[13px] border border-border bg-border md:grid-cols-4">
        {Array.from({ length: 4 }).map((_, index) => (
          <div key={index} className="bg-card px-5 py-5">
            <Skeleton className="h-4 w-28" />
            <Skeleton className="mt-4 h-9 w-20" />
          </div>
        ))}
      </div>
      <div className="grid gap-[18px] xl:grid-cols-[minmax(0,2.4fr)_minmax(276px,1fr)]">
        <div className="rounded-[13px] border border-border bg-card p-5">
          <Skeleton className="h-5 w-40" />
          <Skeleton className="mt-5 h-[220px] w-full" />
        </div>
        <div className="rounded-[13px] border border-border bg-card p-5">
          <Skeleton className="h-5 w-36" />
          <div className="mt-5 grid gap-3">
            {Array.from({ length: 5 }).map((_, index) => (
              <Skeleton key={index} className="h-7 w-full" />
            ))}
          </div>
        </div>
      </div>
      <div className="rounded-[13px] border border-border bg-card p-5">
        <Skeleton className="h-5 w-44" />
        <div className="mt-5 grid gap-3">
          {Array.from({ length: 4 }).map((_, index) => (
            <Skeleton key={index} className="h-8 w-full" />
          ))}
        </div>
      </div>
    </div>
  );
}
