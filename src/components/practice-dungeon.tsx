"use client";

import { useRef, useState } from "react";
import {
  ArrowDown,
  ArrowLeft,
  ArrowRight,
  ArrowUp,
  Flag,
  RefreshCw,
  Route,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { cn } from "@/lib/utils";

const MAPS = [
  [
    "###########",
    "#...#.....#",
    "###.#.###.#",
    "#...#...#.#",
    "#.#####.#.#",
    "#.......#E#",
    "###########",
  ],
  [
    "###########",
    "#.#...#...#",
    "#.#.#.#.#.#",
    "#...#...#.#",
    "#.#######.#",
    "#.......#E#",
    "###########",
  ],
];

const DIRECTIONS = [
  { key: "ArrowLeft", dx: -1, dy: 0, label: "Move left", icon: ArrowLeft },
  { key: "ArrowUp", dx: 0, dy: -1, label: "Move up", icon: ArrowUp },
  { key: "ArrowDown", dx: 0, dy: 1, label: "Move down", icon: ArrowDown },
  { key: "ArrowRight", dx: 1, dy: 0, label: "Move right", icon: ArrowRight },
];

export function PracticeDungeon() {
  const [difficulty, setDifficulty] = useState(0);
  const [px, setPx] = useState(1);
  const [py, setPy] = useState(1);
  const directionControlsRef = useRef<HTMLDivElement>(null);
  const [feedback, setFeedback] = useState(
    "Row 2, column 2. Exit at row 6, column 10.",
  );

  const map = MAPS[difficulty];

  function reset(nextDifficulty = difficulty) {
    setDifficulty(nextDifficulty);
    setPx(1);
    setPy(1);
    setFeedback("Row 2, column 2. Exit at row 6, column 10.");
  }

  function move(dx: number, dy: number) {
    const nextX = px + dx;
    const nextY = py + dy;
    const target = map[nextY]?.[nextX];
    if (!target || target === "#") {
      setFeedback(
        `Wall. Row ${py + 1}, column ${px + 1}. Exit at row 6, column 10.`,
      );
      return;
    }
    setPx(nextX);
    setPy(nextY);
    setFeedback(
      target === "E"
        ? "Exit reached · Practice complete"
        : `Row ${nextY + 1}, column ${nextX + 1}. Exit at row 6, column 10.`,
    );
  }

  function handleKeyDown(event: React.KeyboardEvent<HTMLDivElement>) {
    const direction = DIRECTIONS.find((item) => item.key === event.key);
    if (!direction) return;
    event.preventDefault();
    move(direction.dx, direction.dy);
  }

  return (
    <div onKeyDown={handleKeyDown}>
      <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
        <Tabs
          value={difficulty === 0 ? "easy" : "standard"}
          onValueChange={(value) =>
            reset(value === "standard" ? 1 : 0)
          }
        >
          <TabsList>
            <TabsTrigger value="easy">Easy</TabsTrigger>
            <TabsTrigger value="standard">Standard</TabsTrigger>
          </TabsList>
        </Tabs>
        <span className="text-xs text-muted-foreground">
          No time limit · No sound · No verification
        </span>
      </div>

      <div
        tabIndex={0}
        role="group"
        aria-label="Practice dungeon. Use the arrow keys or buttons to move the knight to the flag."
        className="mx-auto grid w-full max-w-[420px] grid-cols-11 overflow-hidden rounded-md border-[5px] border-[#224632] bg-[#e2edce] outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
      >
        {map.flatMap((row, y) =>
          [...row].map((cell, x) => {
            const isPlayer = px === x && py === y;
            return (
              <span
                key={`${x}-${y}`}
                className={cn(
                  "grid aspect-square min-w-0 place-items-center text-[#173624]",
                  cell === "#" &&
                    "border border-[#294c37] bg-[#487251] shadow-[inset_0_3px_#779463,inset_0_-4px_#32513c]",
                )}
              >
                {isPlayer ? (
                  <b className="text-xl leading-none" aria-label="Knight">
                    ♞
                  </b>
                ) : cell === "E" ? (
                  <Flag
                    className="size-4 fill-[#b96618] text-[#b96618]"
                    aria-label="Exit flag"
                  />
                ) : null}
              </span>
            );
          }),
        )}
      </div>

      <div
        ref={directionControlsRef}
        className="mt-4 flex flex-wrap justify-center gap-2"
        aria-label="Practice direction controls"
      >
        {DIRECTIONS.map((direction) => {
          const Icon = direction.icon;
          return (
            <Button
              key={direction.key}
              variant="outline"
              size="icon"
              aria-label={direction.label}
              title={direction.label}
              onClick={() => move(direction.dx, direction.dy)}
            >
              <Icon />
            </Button>
          );
        })}
        <Button
          variant="outline"
          size="icon"
          aria-label="Reset practice dungeon"
          title="Reset maze"
          onClick={() => reset()}
        >
          <RefreshCw />
        </Button>
      </div>

      <p
        role="status"
        aria-live="polite"
        className="mt-3 min-h-5 text-center text-xs text-muted-foreground"
      >
        {feedback}
      </p>

      <div className="mt-4 flex justify-center">
        <Button
          variant="outline"
          onClick={() => {
            directionControlsRef.current
              ?.querySelector<HTMLButtonElement>("button")
              ?.focus();
            setFeedback(
              "Practice sandbox only. Direction controls are focused below; this preview does not create a server challenge or clearance.",
            );
          }}
        >
          <Route />
          Show practice direction controls
        </Button>
      </div>
    </div>
  );
}
