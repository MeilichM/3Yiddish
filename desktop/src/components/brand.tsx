import { cn } from "@/lib/utils";

/**
 * Shreiber's logo: the pixel wordmark (the same bitmaps as assets/readme/logo.svg), drawn as
 * crisp SVG.
 */

const GLYPHS: Record<string, string[]> = {
  S: [".####", "#....", "#....", ".###.", "....#", "....#", "####."],
  H: ["#...#", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"],
  R: ["####.", "#...#", "#...#", "####.", "#.#..", "#..#.", "#...#"],
  E: ["#####", "#....", "#....", "####.", "#....", "#....", "#####"],
  I: ["###", ".#.", ".#.", ".#.", ".#.", ".#.", "###"],
  B: ["####.", "#...#", "#...#", "####.", "#...#", "#...#", "####."],
};

/** The rows of a bitmap as runs of filled pixels, so each run is one rectangle. */
function runs(rows: string[], x0: number) {
  const out: { x: number; y: number; w: number }[] = [];
  rows.forEach((row, y) => {
    for (let x = 0; x < row.length; ) {
      if (row[x] !== "#") {
        x++;
        continue;
      }
      let w = 0;
      while (row[x + w] === "#") w++;
      out.push({ x: x0 + x, y, w });
      x += w;
    }
  });
  return out;
}

/** "SHREIBER": the S in the brand red, the other letters in the brand blue. */
export function Wordmark({ className, title = "Shreiber" }: { className?: string; title?: string }) {
  const word = "SHREIBER";
  const parts: { x: number; y: number; w: number; red: boolean }[] = [];
  let x = 0;
  for (const letter of word) {
    const rows = GLYPHS[letter];
    for (const r of runs(rows, x)) parts.push({ ...r, red: x === 0 });
    x += rows[0].length + 1;
  }
  const width = x - 1;
  return (
    <svg
      role="img"
      aria-label={title}
      viewBox={`0 0 ${width} 7`}
      shapeRendering="crispEdges"
      className={cn("h-4 w-auto", className)}
    >
      {parts.map((p, i) => (
        <rect key={i} x={p.x} y={p.y} width={p.w} height={1} fill={p.red ? "var(--brand-red)" : "var(--brand-blue)"} />
      ))}
    </svg>
  );
}
