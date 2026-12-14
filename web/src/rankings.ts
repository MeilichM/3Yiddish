import { z } from 'zod'

const count = z.int().nonnegative()
const score = z.number().nonnegative()
const contributor = z.object({
  display_name: z.string().trim().min(1).max(128),
  rank: count.positive(),
  points: count,
  tier_badge: z.string(),
  accepted_clips_count: count,
  approved_zip_minutes: score,
})
const run = z.object({
  id: z.string(),
  model_name: z.string(),
  hosted_or_local: z.string(),
  clips_count: count,
  speakers_count: count,
  ww100: score,
  ci95: score,
  conversational: score.nullable(),
  lk: score.nullable(),
  fast_yinglish: score.nullable(),
  silence_fp: score.nullable(),
})
const board = z.object({
  window: z.enum(['week', 'month', 'all']),
  contributors: z.array(contributor),
})
const bench = z.object({
  metric: z.literal('WW/100 v2'),
  sealed_clips: count,
  public_threshold_clips: count.positive(),
  public_threshold_speakers: count.positive(),
  runs: z.array(run),
})
export type Period = z.infer<typeof board>['window']
export type Category = 'points' | 'accepted_clips_count' | 'approved_zip_minutes'
export type Run = z.infer<typeof run>
export type Column = Exclude<keyof Run, 'id'>
export type Board = z.infer<typeof board>
export type Bench = z.infer<typeof bench>

export function parseBoard(data: unknown, period: Period) {
  const result = board.parse(data)
  if (result.window !== period) throw Error('Wrong period')
  return result
}
export function parseBench(data: unknown) {
  const result = bench.parse(data)
  const clips = Math.max(150, result.public_threshold_clips)
  const speakers = Math.max(20, result.public_threshold_speakers)
  result.runs = result.runs.filter(
    (r) => result.sealed_clips >= clips && r.clips_count >= clips && r.speakers_count >= speakers,
  )
  return result
}
export function byCategory(data: Board, key: Category) {
  return data.contributors
    .filter((c) => c[key] > 0)
    .sort((a, b) => b[key] - a[key] || a.rank - b.rank)
}
export function sortedRuns(rows: Run[], key: Column, descending: boolean) {
  return [...rows].sort((a, b) => {
    const x = a[key],
      y = b[key]
    if (x === null || y === null) return Number(x === null) - Number(y === null)
    const delta =
      typeof x === 'number' && typeof y === 'number' ? x - y : String(x).localeCompare(String(y))
    return descending ? -delta : delta
  })
}
