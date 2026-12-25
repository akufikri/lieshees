"use client";

import { DetailList } from "@/components/detail-list";
import { Notice } from "@/components/notice";
import { PageHeader } from "@/components/page-header";
import { Panel } from "@/components/panel";
import { PracticeDungeon } from "@/components/practice-dungeon";

export default function ChallengePage() {
  return (
    <>
      <PageHeader />

      <div className="grid gap-[18px]">
        <Notice>
          Server-side challenge configuration, session verification, metrics
          and alternative-routing APIs are not implemented in the backend yet.
          The dungeon below is a client-side practice preview and does not
          verify visitors.
        </Notice>

        <div className="grid gap-[18px] xl:grid-cols-[minmax(0,1.25fr)_minmax(280px,0.75fr)]">
          <Panel
            title="Practice dungeon preview"
            description="Move the knight to the flag using the arrow keys or on-screen controls."
          >
            <PracticeDungeon />
          </Panel>

          <Panel title="Implementation status">
            <DetailList
              items={[
                {
                  label: "Server-side challenge sessions",
                  value: "Not implemented",
                },
                {
                  label: "Puzzle verification",
                  value: "Client-side practice only",
                },
                {
                  label: "Challenge metrics",
                  value: "Not available",
                },
                {
                  label: "Accessible alternative",
                  value: "Preview action only",
                },
                {
                  label: "Time limit",
                  value: "None in practice preview",
                },
              ]}
            />
            <Notice tone="info" className="mt-4">
              A completed challenge is one signal, not proof that a visitor is
              human. Accessible alternatives must remain available when
              server-side challenges are implemented.
            </Notice>
          </Panel>
        </div>
      </div>
    </>
  );
}
