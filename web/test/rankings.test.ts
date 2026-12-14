import test from 'node:test'
import assert from 'node:assert/strict'
import { parseBoard, byCategory, parseBench, sortedRuns } from '../src/rankings.ts'

test('only allowlisted contributor fields survive and categories retain official ranks', () => {
  const person = {
    rank: 1,
    display_name: 'א',
    tier_badge: 'Builder',
    points: 100,
    accepted_clips_count: 10,
    approved_zip_minutes: 0,
    jtech_user_id: 99,
    balance_credits: 300,
  }
  const raw = {
    window: 'week',
    contributors: [person, { ...person, rank: 2, points: 75, approved_zip_minutes: 3 }],
  }
  assert.throws(() => parseBoard(raw, 'all'))
  const board = parseBoard(raw, 'week')
  assert.equal('jtech_user_id' in board.contributors[0], false)
  assert.equal('balance_credits' in board.contributors[0], false)
  assert.deepEqual(
    byCategory(board, 'approved_zip_minutes').map((c) => c.rank),
    [2],
  )
  assert.deepEqual(
    byCategory(board, 'points').map((c) => c.rank),
    [1, 2],
  )
})
test('benchmark requires enough sealed clips, run clips and speakers, with missing metrics last', () => {
  const run = {
    id: 'a',
    model_name: 'A',
    ww100: 12,
    ci95: 0.3,
    conversational: 8,
    lk: null,
    fast_yinglish: 11,
    silence_fp: 0,
    hosted_or_local: 'local',
    clips_count: 150,
    speakers_count: 20,
  }
  const raw = {
    metric: 'WW/100 v2',
    sealed_clips: 150,
    public_threshold_clips: 150,
    public_threshold_speakers: 20,
    runs: [
      run,
      { ...run, id: 'b', lk: 3 },
      { ...run, id: 'c', speakers_count: 19 },
      { ...run, id: 'd', clips_count: 149 },
    ],
  }
  assert.equal(parseBench({ ...raw, sealed_clips: 149 }).runs.length, 0)
  assert.equal(parseBench({ ...raw, public_threshold_speakers: 21 }).runs.length, 0)
  const { runs } = parseBench(raw)
  for (const desc of [true, false])
    assert.deepEqual(
      sortedRuns(runs, 'lk', desc).map((r) => r.id),
      ['b', 'a'],
    )
})
