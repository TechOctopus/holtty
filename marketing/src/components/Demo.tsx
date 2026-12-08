import { useEffect, useRef, useState } from "react";

import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { SCENARIOS, type ScenarioKey } from "@/lib/demo/data";
import { mount, type Demo as DemoHandle } from "@/lib/demo/engine";
import "@/lib/demo/demo.css";
import { detectedOS, PLATFORMS, SYSTEMS, type OS } from "@/lib/platform";

const pill =
  "h-8 rounded-full px-4 text-muted-foreground hover:bg-transparent hover:text-foreground data-[state=on]:bg-foreground data-[state=on]:font-semibold data-[state=on]:text-background data-[state=on]:hover:text-background";

/** The interactive copy of the app, with switches for the system it is shown on and what that system is doing. */
export default function Demo({ version = null }: { version?: string | null }) {
  const host = useRef<HTMLDivElement>(null);
  const demo = useRef<DemoHandle | null>(null);
  // The server renders macOS; the visitor's own system takes over once the island is on the page.
  const [os, setOs] = useState<OS>("mac");
  const [scenario, setScenario] = useState<ScenarioKey>("everyday");

  useEffect(() => {
    const start = detectedOS() ?? "mac";
    setOs(start);
    // The demo ends a scenario itself when its app is quit on a page.
    demo.current = mount(host.current!, start, { scenario: "everyday", onScenario: setScenario, version });
    return () => demo.current?.destroy();
  }, []);

  useEffect(() => demo.current?.setOS(os), [os]);
  useEffect(() => demo.current?.setScenario(scenario), [scenario]);

  const about = SCENARIOS.find((s) => s.key === scenario)!;

  return (
    <div className="hd-shell">
      <div className="mb-6 flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
        <div className="min-w-0">
          <ToggleGroup
            type="single"
            value={scenario}
            onValueChange={(v) => v && setScenario(v as ScenarioKey)}
            spacing={1}
            aria-label="What the machine is doing"
            className="max-w-full flex-wrap rounded-3xl border bg-card p-1"
          >
            {SCENARIOS.map((s) => (
              <ToggleGroupItem key={s.key} value={s.key} className={pill} title={s.blurb}>
                {s.label}
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
          <p className="mt-2 px-2 text-sm text-muted-foreground" aria-live="polite">
            {about.blurb}
          </p>
        </div>
        <ToggleGroup
          type="single"
          value={os}
          onValueChange={(v) => v && setOs(v as OS)}
          spacing={1}
          aria-label="Show the app as it looks on"
          className="shrink-0 rounded-full border bg-card p-1"
        >
          {SYSTEMS.map((s) => (
            <ToggleGroupItem key={s} value={s} className={pill}>
              {PLATFORMS[s].label}
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
      </div>
      <div ref={host} className="hd-root" />
    </div>
  );
}
