import { describe, expect, it } from 'vitest'
import {
  decisionSteps,
  deviationSteps,
  findMoveSteps,
  findRounds,
  nextInList,
  prevInList,
  roundAt,
  roundTurn,
} from './reviewNavigation'
import type { MjaiEvent } from '@/types'

const events: MjaiEvent[] = [
  { type: 'start_game', names: ['a', 'b', 'c', 'd'], id: 3, num_players: 4 },
  {
    type: 'start_kyoku',
    bakaze: 'E',
    dora_marker: '1m',
    kyoku: 1,
    honba: 0,
    kyotaku: 0,
    oya: 0,
    scores: [25000, 25000, 25000, 25000],
    tehais: [Array(13).fill('?'), Array(13).fill('?'), Array(13).fill('?'), Array(13).fill('?')],
    num_players: 4,
  },
  { type: 'tsumo', actor: 0, pai: '1p' },
  { type: 'dahai', actor: 0, pai: '1p', tsumogiri: true },
  { type: 'reach', actor: 1, pai: '2p' },
  { type: 'dahai', actor: 1, pai: '2p', tsumogiri: false },
  { type: 'reach_accepted', actor: 1 },
  { type: 'dora', dora_marker: '9s' },
  { type: 'hora', actor: 1, target: 2, deltas: [0, 8000, -8000, 0] },
  { type: 'end_kyoku' },
  {
    type: 'start_kyoku',
    bakaze: 'E',
    dora_marker: '3p',
    kyoku: 2,
    honba: 1,
    kyotaku: 1,
    oya: 1,
    scores: [25000, 33000, 21000, 21000],
    tehais: [Array(13).fill('?'), Array(13).fill('?'), Array(13).fill('?'), Array(13).fill('?')],
    num_players: 4,
  },
  { type: 'tsumo', actor: 1, pai: '5m' },
]

describe('reviewNavigation', () => {
  it('finds rounds and maps a step to its round', () => {
    const rounds = findRounds(events)
    expect(rounds).toHaveLength(2)
    expect(rounds[0]).toMatchObject({ index: 0, startStep: 1, endStep: 9, kyoku: 1, honba: 0 })
    expect(rounds[1]).toMatchObject({ index: 1, startStep: 10, endStep: 11, kyoku: 2, honba: 1 })
    expect(roundAt(rounds, 0)).toBeNull()
    expect(roundAt(rounds, 1)?.index).toBe(0)
    expect(roundAt(rounds, 9)?.index).toBe(0)
    expect(roundAt(rounds, 10)?.index).toBe(1)
  })

  it('steps through player moves only, skipping housekeeping events', () => {
    const moves = findMoveSteps(events)
    expect(moves).toEqual([2, 3, 4, 5, 8, 11])
    expect(prevInList(moves, 2)).toBeNull()
    expect(prevInList(moves, 3)).toBe(2)
    expect(prevInList(moves, 10)).toBe(8)
    expect(nextInList(moves, 1)).toBe(2)
    expect(nextInList(moves, 5)).toBe(8)
    expect(nextInList(moves, 11)).toBeNull()
  })

  it('reports the move position within the current round', () => {
    const rounds = findRounds(events)
    const moves = findMoveSteps(events)
    expect(roundTurn(rounds[0], moves, 1)).toEqual({ turn: 0, total: 5 })
    expect(roundTurn(rounds[0], moves, 2)).toEqual({ turn: 1, total: 5 })
    expect(roundTurn(rounds[0], moves, 7)).toEqual({ turn: 4, total: 5 })
    expect(roundTurn(rounds[0], moves, 9)).toEqual({ turn: 5, total: 5 })
    expect(roundTurn(rounds[1], moves, 10)).toEqual({ turn: 0, total: 1 })
    expect(roundTurn(rounds[1], moves, 11)).toEqual({ turn: 1, total: 1 })
  })

  it('finds decisions where the player diverged from the bot top choice', () => {
    const steps = deviationSteps([
      { step: 5, replies: [], chosen: [], chosen_index: [0] },
      { step: 2, replies: [], chosen: [], chosen_index: [1] },
      { step: 8, replies: [], chosen: [], chosen_index: [0, null] },
      { step: 9, replies: [], chosen: [], chosen_index: [] },
      {
        step: 11,
        replies: [],
        chosen: [],
        chosen_index: [1],
        preempted: true,
      },
    ])
    expect(steps).toEqual([2, 8])
  })

  it('navigates between decision steps', () => {
    const steps = decisionSteps([
      { step: 8, replies: [], chosen: [], chosen_index: [] },
      { step: 2, replies: [], chosen: [], chosen_index: [] },
      { step: 5, replies: [], chosen: [], chosen_index: [] },
    ])
    expect(steps).toEqual([2, 5, 8])
    expect(prevInList(steps, 2)).toBeNull()
    expect(prevInList(steps, 6)).toBe(5)
    expect(nextInList(steps, 2)).toBe(5)
    expect(nextInList(steps, 6)).toBe(8)
    expect(nextInList(steps, 8)).toBeNull()
  })
})
