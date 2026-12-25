import { cn } from "@/lib/utils";

export function StatusArt({ className }: { className?: string }) {
  const trees = Array.from({ length: 23 }, (_, index) => {
    const x = index * 8;
    const h = 6 + (index % 4) * 3;
    const y = 34 - Math.round(4 * Math.cos(index / 3));
    return (
      <path
        key={index}
        fill={index % 2 ? "#6b945c" : "#477a54"}
        d={`M${x} ${y}v-4h-3v-3h1v-4h1v-${h / 3}h2v${h / 3}h1v4h1v3h-2v4Z`}
      />
    );
  });

  return (
    <svg
      className={cn("h-16 w-full", className)}
      viewBox="0 0 180 36"
      preserveAspectRatio="none"
      shapeRendering="crispEdges"
      aria-hidden="true"
    >
      <circle cx="129" cy="15" r="10" fill="#e6f2ac" />
      <path
        fill="#dfebd6"
        d="M0 18h15v-3h15v4h14v4h14v-5h8v-4h8v4h20v6h20v-4h20v-4h16v-3h11v4h19v19H0Z"
      />
      <path
        fill="#aaca87"
        d="M0 19h12v4h16v4h9v2h85v-5h16v-3h18v-3h24v18H0Z"
      />
      {trees}
      <path
        fill="#244f3a"
        d="M0 27h25v4h22v-3h19v-3h9V11h3v3h3v-3h3v8h3V7h3v3h3V7h2v12h3v-8h3v3h3v-3h3v14h12v3h11v3h25v-4h25v9H0Z"
      />
      <path
        fill="#c9ed8a"
        d="M87 30V22h2v-2h4v2h2v8h5v3h7v3H85v-3h5v-3ZM79 18h2v4h-2zM101 18h2v4h-2z"
      />
      <path fill="#176947" d="M90 8V0h9v3h-8v5Z" />
    </svg>
  );
}
