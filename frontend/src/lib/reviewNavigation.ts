import type { MjaiEvent, ReviewDecision } from '@/types'

/** One hand (kyoku) in a recorded game, from its `start_kyoku` to the event before the next one. */
export type ReviewRound = {
  /** 0-based index among the game's rounds. */
  index: number
  /** Event index of `start_kyoku`. */
  startStep: number
  /** Last event index belonging to this round. */
  endStep: number
  bakaze: string
  kyoku: number
  honba: number
  kyotaku: number
  oya: number
}

export function findRounds(events: MjaiEvent[]): ReviewRound[] {
  const starts: { step: number; ev: Extract<MjaiEvent, { type: 'start_kyoku' }> }[] = []
  events.forEach((ev, step) => {
    if (ev.type === 'start_kyoku') starts.push({ step, ev })
  })
  return starts.map(({ step, ev }, i) => ({
    index: i,
    startStep: step,
    endStep: i + 1 < starts.length ? starts[i + 1].step - 1 : events.length - 1,
    bakaze: ev.bakaze,
    kyoku: ev.kyoku,
    honba: ev.honba,
    kyotaku: ev.kyotaku,
    oya: ev.oya,
  }))
}

/** The round containing `step`, or null for events before the first hand. */
export function roundAt(rounds: ReviewRound[], step: number): ReviewRound | null {
  let found: ReviewRound | null = null
  for (const r of rounds) {
    if (r.startStep <= step) found = r
    else break
  }
  return found
}

/** Player actions worth stepping through with previous/next move. */
export function isMoveEvent(ev: MjaiEvent): boolean {
  switch (ev.type) {
    case 'tsumo':
    case 'dahai':
    case 'chi':
    case 'pon':
    case 'daiminkan':
    case 'ankan':
    case 'kakan':
    case 'kita':
    case 'reach':
    case 'hora':
    case 'ryukyoku':
      return true
    default:
      return false
  }
}

export function findMoveSteps(events: MjaiEvent[]): number[] {
  const out: number[] = []
  events.forEach((ev, step) => {
    if (isMoveEvent(ev)) out.push(step)
  })
  return out
}

export function prevInList(steps: number[], step: number): number | null {
  let found: number | null = null
  for (const s of steps) {
    if (s < step) found = s
    else break
  }
  return found
}

export function nextInList(steps: number[], step: number): number | null {
  for (const s of steps) {
    if (s > step) return s
  }
  return null
}

export function decisionSteps(decisions: ReviewDecision[]): number[] {
  return decisions.map((d) => d.step).sort((a, b) => a - b)
}

/** Decision steps where the player did not pick the bot's top item. */
export function deviationSteps(decisions: ReviewDecision[]): number[] {
  return decisions
    .filter(
      (d) =>
        !d.preempted &&
        d.chosen_index.length > 0 &&
        d.chosen_index.some((idx) => idx !== 0),
    )
    .map((d) => d.step)
    .sort((a, b) => a - b)
}

/** 1-based move position within the round (0 at the round's start). */
export function roundTurn(
  round: ReviewRound,
  moveSteps: number[],
  step: number,
): { turn: number; total: number } {
  let turn = 0
  let total = 0
  for (const s of moveSteps) {
    if (s < round.startStep || s > round.endStep) continue
    total += 1
    if (s <= step) turn += 1
  }
  return { turn, total }
}
