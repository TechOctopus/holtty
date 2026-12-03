import { useEffect, useRef, useState } from "react";

import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { mount, type Demo as DemoHandle } from "@/lib/demo/engine";
import "@/lib/demo/demo.css";
import { detectedOS, PLATFORMS, SYSTEMS, type OS } from "@/lib/platform";

/** The interactive copy of the app, with a switch for the system it is shown on. */
export default function Demo() {
  const host = useRef<HTMLDivElement>(null);
  const demo = useRef<DemoHandle | null>(null);
  // The server renders macOS; the visitor's own system takes over once the island is on the page.
  const [os, setOs] = useState<OS>("mac");

  useEffect(() => {
    const start = detectedOS() ?? "mac";
    setOs(start);
    demo.current = mount(host.current!, start);
    return () => demo.current?.destroy();
  }, []);

  useEffect(() => demo.current?.setOS(os), [os]);

  return (
    <div className="hd-shell">
      <ToggleGroup
        type="single"
        value={os}
        onValueChange={(v) => v && setOs(v as OS)}
        spacing={1}
        aria-label="Show the app as it looks on"
        className="mx-auto mb-6 rounded-full border bg-card p-1 sm:mr-0"
      >
        {SYSTEMS.map((s) => (
          <ToggleGroupItem
            key={s}
            value={s}
            className="h-8 rounded-full px-4 text-muted-foreground hover:bg-transparent hover:text-foreground data-[state=on]:bg-foreground data-[state=on]:font-semibold data-[state=on]:text-background data-[state=on]:hover:text-background"
          >
            {PLATFORMS[s].label}
          </ToggleGroupItem>
        ))}
      </ToggleGroup>
      <div ref={host} className="hd-root" />
    </div>
  );
}
