"use client";

import { useId, useState } from "react";
import { formatDate, formatDecimal, formatNumber } from "@/lib/format";
import type { DailyTraffic } from "@/lib/types";

export function TrafficChart({ daily }: { daily: DailyTraffic[] }) {
  const [activeIndex, setActiveIndex] = useState<number | null>(null);
  const gradientId = useId().replaceAll(":", "");

  if (daily.length === 0) {
    return (
      <div className="flex h-[230px] items-center justify-center rounded-lg border border-dashed border-border text-sm text-muted-foreground">
        No stored events in this 14-day window.
      </div>
    );
  }

  const maxEvents = Math.max(1, ...daily.map((day) => day.events));
  const risks = daily.flatMap((day) => day.max_risk == null ? [] : [day.max_risk]);
  const maxRisk = Math.max(1, ...risks);
  const count = daily.length;
  const xAt = (index: number) =>
    count > 1 ? (index / (count - 1)) * 800 : 400;
  const yEvents = (value: number) => 100 - (value / maxEvents) * 100;
  const yRisk = (value: number) => 100 - (value / maxRisk) * 100;

  const eventPath =
    count === 1
      ? `M0 ${yEvents(daily[0].events)} L800 ${yEvents(daily[0].events)}`
      : daily
          .map(
            (day, index) =>
              `${index ? "L" : "M"}${xAt(index)} ${yEvents(day.events)}`,
          )
          .join(" ");
  const areaPath =
    count === 1
      ? `M0 100 L0 ${yEvents(daily[0].events)} L800 ${yEvents(
          daily[0].events,
        )} L800 100 Z`
      : `${eventPath} L800 100 L0 100 Z`;
  const riskPath = daily
    .map((day, index) => {
      if (day.max_risk == null) return "";
      const command = index > 0 && daily[index - 1].max_risk != null ? "L" : "M";
      return `${command}${xAt(index)} ${yRisk(day.max_risk)}`;
    })
    .join(" ");

  const active = activeIndex === null ? null : daily[activeIndex];
  const activeX = activeIndex === null ? 0 : xAt(activeIndex) / 8;
  const tickIndexes = Array.from(
    new Set([
      0,
      Math.floor((count - 1) / 4),
      Math.floor((count - 1) / 2),
      Math.floor(((count - 1) * 3) / 4),
      count - 1,
    ]),
  ).sort((a, b) => a - b);

  function setFromPointer(event: React.PointerEvent<HTMLDivElement>) {
    const rect = event.currentTarget.getBoundingClientRect();
    const ratio = Math.min(
      1,
      Math.max(0, (event.clientX - rect.left) / rect.width),
    );
    setActiveIndex(Math.round(ratio * (count - 1)));
  }

  function handleKeyDown(event: React.KeyboardEvent<HTMLDivElement>) {
    if (event.key !== "ArrowRight" && event.key !== "ArrowLeft") return;
    event.preventDefault();
    setActiveIndex((current) => {
      const base = current ?? count - 1;
      const delta = event.key === "ArrowRight" ? 1 : -1;
      return Math.max(0, Math.min(count - 1, base + delta));
    });
  }

  return (
    <div>
      <div className="flex flex-wrap items-center gap-x-4 gap-y-1.5 text-xs text-[#536158]">
        <span className="inline-flex items-center gap-1.5">
          <i className="size-2 rounded-full bg-[#16825b]" />
          Stored events
        </span>
        <span className="inline-flex items-center gap-1.5">
          <i className="size-2 rounded-full bg-[#ce8a28]" />
          Max risk
        </span>
      </div>
      <p className="mt-1.5 text-[11px] text-muted-foreground">
        Left axis · stored events / Right axis · max risk
      </p>

      <div className="relative mb-8 ml-11 mr-11 mt-6 h-[190px]">
        {[0, 25, 50, 75, 100].map((level) => (
          <div
            key={level}
            className="pointer-events-none absolute inset-x-0 border-b border-dashed border-[#dfe6dd]"
            style={{ bottom: `${level}%` }}
          >
            <span className="absolute right-full mr-2.5 -translate-y-1/2 text-[11px] text-muted-foreground">
              {formatNumber(Math.round((maxEvents * level) / 100))}
            </span>
            <span className="absolute left-full ml-2.5 -translate-y-1/2 text-[11px] text-muted-foreground">
              {risks.length ? formatDecimal((maxRisk * level) / 100, 2) : "—"}
            </span>
          </div>
        ))}

        <div
          role="img"
          tabIndex={0}
          aria-label="Stored event volume and maximum risk over the last 14 days. Use the left and right arrow keys to inspect values."
          className="absolute inset-0 cursor-crosshair outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
          onPointerMove={setFromPointer}
          onPointerLeave={() => setActiveIndex(null)}
          onFocus={() => setActiveIndex((current) => current ?? count - 1)}
          onBlur={() => setActiveIndex(null)}
          onKeyDown={handleKeyDown}
        >
          <svg
            viewBox="0 0 800 100"
            preserveAspectRatio="none"
            className="absolute inset-0 h-full w-full overflow-visible"
            aria-hidden="true"
          >
            <defs>
              <linearGradient id={gradientId} x2="0" y2="1">
                <stop stopColor="#79cca1" stopOpacity="0.45" />
                <stop offset="1" stopColor="#79cca1" stopOpacity="0.04" />
              </linearGradient>
            </defs>
            <path d={areaPath} fill={`url(#${gradientId})`} />
            <path
              d={eventPath}
              fill="none"
              stroke="#16825b"
              strokeWidth="2.3"
              strokeLinejoin="round"
              vectorEffect="non-scaling-stroke"
            />
            <path
              d={riskPath}
              fill="none"
              stroke="#ce8a28"
              strokeWidth="1.7"
              strokeLinejoin="round"
              vectorEffect="non-scaling-stroke"
            />
            {daily.map((day, index) =>
              day.max_risk == null ? null : (
                <circle
                  key={day.date}
                  cx={xAt(index)}
                  cy={yRisk(day.max_risk)}
                  r="2"
                  fill="#ce8a28"
                  vectorEffect="non-scaling-stroke"
                />
              ),
            )}
            {activeIndex !== null && (
              <line
                x1={xAt(activeIndex)}
                x2={xAt(activeIndex)}
                y1="0"
                y2="100"
                stroke="#18211d"
                strokeOpacity="0.25"
                strokeWidth="1"
                vectorEffect="non-scaling-stroke"
              />
            )}
          </svg>

          {active && (
            <div
              key={activeIndex}
              role="status"
              className="pointer-events-none absolute top-2 w-[176px] -translate-x-1/2 rounded-lg bg-[#192e23] px-2.5 py-2 text-xs leading-relaxed text-white shadow-md"
              style={{
                left: `clamp(88px, ${activeX}%, calc(100% - 88px))`,
              }}
            >
              <div className="font-medium">{formatDate(active.date)}</div>
              <div>Events · {formatNumber(active.events)}</div>
              <div>Avg risk · {formatDecimal(active.avg_risk, 2)}</div>
              <div>Max risk · {formatDecimal(active.max_risk, 2)}</div>
            </div>
          )}
        </div>
      </div>

      <div className="ml-11 mr-11 flex justify-between text-[11px] text-muted-foreground">
        {tickIndexes.map((index) => (
          <span key={index}>{formatDate(daily[index].date).slice(5)}</span>
        ))}
      </div>
    </div>
  );
}
