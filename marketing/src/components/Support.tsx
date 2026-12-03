import type { ReactNode } from "react";

import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table";
import { ramp, rampMax, rgba, type RampName } from "@/lib/color";
import { PLATFORMS, SYSTEMS, type OS } from "@/lib/platform";

const YES = "yes";
type Support = typeof YES | { text: string; missing?: boolean };

interface Row {
  page: string;
  shows: string;
  /** A tiny three-row graph in the page's own colours: column heights, and a ramp or one colour per row. */
  glyph: { heights: number[]; colors: RampName | string[] };
  support: Record<OS, Support>;
}

const ROWS: Row[] = [
  {
    page: "Processes",
    shows: "Every process with its CPU share, memory and age. Filter by name, sort by CPU or memory, and quit your own processes with two clicks.",
    glyph: { heights: [1, 2, 3, 2, 3], colors: "cpu" },
    support: { mac: YES, win: YES, linux: YES },
  },
  {
    page: "Memory",
    shows: "RAM and swap by what holds them: your apps, the system, files in RAM, the kernel and the cache. Open an app to see its processes.",
    glyph: { heights: [3, 3, 2, 3, 3], colors: ["#569cff", "#aa7eff", "#ffac40"] },
    support: { mac: YES, win: YES, linux: YES },
  },
  {
    page: "GPU",
    shows: "Which processes use the GPU, each one’s share of it and the video memory it holds.",
    glyph: { heights: [1, 1, 2, 3, 1], colors: "gpu" },
    support: { mac: { text: "Apple GPUs" }, win: { text: "NVIDIA" }, linux: { text: "NVIDIA, Intel, AMD" } },
  },
  {
    page: "Temperature",
    shows: "Every sensor with its range over the last 10 minutes, and the speed of each fan.",
    glyph: { heights: [2, 2, 3, 3, 3], colors: "temp" },
    support: { mac: YES, win: YES, linux: YES },
  },
  {
    page: "Network",
    shows: "Download and upload for each process, now and since you opened the page.",
    glyph: { heights: [2, 1, 3, 1, 2], colors: "down" },
    support: { mac: YES, win: { text: "Not reported by Windows", missing: true }, linux: { text: "TCP only" } },
  },
  {
    page: "Disk",
    shows: "What fills each drive, by category, with probable junk marked and buttons to clear caches or empty the Trash. Folders the system needs are never touched.",
    glyph: { heights: [3, 3, 3, 3, 2], colors: ["#3b82f6", "#22c55e", "#f97316"] },
    support: { mac: YES, win: YES, linux: YES },
  },
];

function Glyph({ heights, colors }: Row["glyph"]) {
  const cells: ReactNode[] = [];
  for (let y = 2; y >= 0; y--)
    for (let x = 0; x < 5; x++) {
      const lit = y < heights[x];
      const color = !lit ? undefined : typeof colors === "string" ? rgba(ramp(colors, (y / 2) * rampMax(colors))) : colors[y];
      cells.push(<i key={`${x}-${y}`} className="size-[5px] rounded-full bg-white/10" style={color ? { background: color } : undefined} />);
    }
  return (
    <span aria-hidden="true" className="inline-grid shrink-0 grid-cols-[repeat(5,5px)] grid-rows-[repeat(3,5px)] gap-0.5">
      {cells}
    </span>
  );
}

function Mark({ value }: { value: Support }) {
  if (value === YES)
    return (
      <span className="inline-flex items-center gap-2">
        <span className="size-2 rounded-full bg-heat-low" aria-hidden="true" />
        <span className="sr-only">Yes</span>
      </span>
    );
  return <span className={value.missing ? "text-faint" : "text-foreground"}>{value.text}</span>;
}

/** What each card opens, and where the systems differ. */
export default function Support() {
  return (
    <div className="overflow-hidden rounded-2xl border bg-card">
      <Table className="text-[15px]">
        <TableHeader>
          <TableRow className="hover:bg-transparent">
            <TableHead className="hidden h-11 pl-5 text-muted-foreground md:table-cell">Page</TableHead>
            <TableHead className="h-11 pl-5 text-muted-foreground md:pl-2">What it shows</TableHead>
            {SYSTEMS.map((os) => (
              <TableHead key={os} className="hidden h-11 w-32 text-muted-foreground md:table-cell">
                {PLATFORMS[os].label}
              </TableHead>
            ))}
          </TableRow>
        </TableHeader>
        <TableBody>
          {ROWS.map((row) => (
            <TableRow key={row.page} className="align-top hover:bg-white/[0.02]">
              <TableCell className="hidden py-4 pl-5 align-top md:table-cell">
                <span className="flex items-center gap-3 font-semibold">
                  <Glyph {...row.glyph} />
                  {row.page}
                </span>
              </TableCell>
              <TableCell className="py-4 pr-5 pl-5 align-top whitespace-normal text-muted-foreground md:pr-2 md:pl-2">
                {/* On narrow screens the page name sits above its text, and the systems below it. */}
                <span className="mb-1.5 flex items-center gap-3 font-semibold text-foreground md:hidden">
                  <Glyph {...row.glyph} />
                  {row.page}
                </span>
                <p className="max-w-[46ch]">{row.shows}</p>
                <dl className="mt-3 grid grid-cols-3 gap-3 text-[13px] md:hidden">
                  {SYSTEMS.map((os) => (
                    <div key={os}>
                      <dt className="text-faint">{PLATFORMS[os].label}</dt>
                      <dd>
                        <Mark value={row.support[os]} />
                      </dd>
                    </div>
                  ))}
                </dl>
              </TableCell>
              {SYSTEMS.map((os) => (
                <TableCell key={os} className="hidden py-4 align-top whitespace-normal md:table-cell">
                  <Mark value={row.support[os]} />
                </TableCell>
              ))}
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  );
}
