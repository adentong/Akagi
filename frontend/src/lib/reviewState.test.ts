import { describe, expect, it } from 'vitest'
import { initialState, stateAt } from './reviewState'
import type { MjaiEvent } from '@/types'

const startGame: MjaiEvent = {
  type: 'start_game',
  names: ['a', 'b', 'c', 'd'],
  id: 2,
  num_players: 4,
}

function startKyoku(tehais: string[][]): MjaiEvent {
  return {
    type: 'start_kyoku',
    bakaze: 'E',
    dora_marker: '1m',
    kyoku: 1,
    honba: 0,
    kyotaku: 0,
    oya: 0,
    scores: [25000, 25000, 25000, 25000],
    tehais,
    num_players: 4,
  }
}

const backs = (n: number) => Array.from({ length: n }, () => '?')

describe('reviewState', () => {
  it('replays a draw and discard for our seat', () => {
    const ourHand = [
      '1m', '2m', '3m', '4p', '5p', '6p', '7p', '8p', '9p', '1s', '2s', '3s', 'E',
    ]
    const events: MjaiEvent[] = [
      startGame,
      startKyoku([backs(13), backs(13), ourHand, backs(13)]),
      { type: 'tsumo', actor: 2, pai: '3p' },
      { type: 'dahai', actor: 2, pai: '3p', tsumogiri: true },
    ]

    const afterStart = stateAt(events, 1)
    expect(afterStart.ourSeat).toBe(2)
    expect(afterStart.round).toMatchObject({ bakaze: 'E', kyoku: 1, honba: 0, kyotaku: 0, oya: 0 })
    expect(afterStart.doraMarkers).toEqual(['1m'])
    expect(afterStart.seats[2].hand).toEqual(ourHand)
    expect(afterStart.seats[2].score).toBe(25000)

    const afterDraw = stateAt(events, 2)
    expect(afterDraw.seats[2].hand).toHaveLength(14)
    expect(afterDraw.seats[2].hand).toContain('3p')
    expect(afterDraw.seats[2].drawn).toBe('3p')
    expect(afterDraw.draws).toBe(1)

    const afterDiscard = stateAt(events, 3)
    expect(afterDiscard.seats[2].hand).toHaveLength(13)
    expect(afterDiscard.seats[2].hand).not.toContain('3p')
    expect(afterDiscard.seats[2].drawn).toBeNull()
    expect(afterDiscard.seats[2].river).toEqual([
      { pai: '3p', tsumogiri: true, riichi: false, called: false },
    ])
    // Replaying an earlier step is independent of later calls.
    expect(stateAt(events, 1).seats[2].river).toHaveLength(0)
    expect(initialState().seats).toHaveLength(0)
  })

  it('removes a discarded tile by value (not tsumogiri) and keeps backs for opponents', () => {
    const ourHand = [
      '1m', '1m', '2m', '3m', '4p', '5p', '6p', '7p', '8p', '9p', '1s', '2s', '3s',
    ]
    const events: MjaiEvent[] = [
      startGame,
      startKyoku([backs(13), backs(13), ourHand, backs(13)]),
      { type: 'tsumo', actor: 2, pai: '9m' },
      { type: 'dahai', actor: 2, pai: '1m', tsumogiri: false },
      // Opponent draws and discards: their hand stays 13 backs.
      { type: 'tsumo', actor: 3, pai: '?' },
      { type: 'dahai', actor: 3, pai: '5m', tsumogiri: false },
    ]
    const st = stateAt(events, 4)
    expect(st.seats[2].hand).toHaveLength(13)
    expect(st.seats[2].hand).toContain('9m')
    expect(st.seats[2].hand.filter((t) => t === '1m')).toHaveLength(1)
    const opp = stateAt(events, 5)
    expect(opp.seats[3].hand).toEqual(backs(13))
    expect(opp.seats[3].river[0].pai).toBe('5m')
  })

  it('places the called tile by source: left, across, right', () => {
    const mk = (): MjaiEvent[] => [
      startGame,
      startKyoku([backs(13), backs(13), backs(13), backs(13)]),
    ]
    // Seat 0 calls a pon on seat 3 (left player) -> called tile leftmost.
    const left = [
      ...mk(),
      { type: 'pon', actor: 0, target: 3, pai: '5p', consumed: ['5p', '5p'] } as MjaiEvent,
    ]
    expect(stateAt(left, 2).seats[0].melds[0].calledIndex).toBe(0)
    // Seat 0 calls a pon on seat 2 (across) -> middle.
    const across = [
      ...mk(),
      { type: 'pon', actor: 0, target: 2, pai: '5p', consumed: ['5p', '5p'] } as MjaiEvent,
    ]
    expect(stateAt(across, 2).seats[0].melds[0].calledIndex).toBe(1)
    // Seat 0 calls a pon on seat 1 (right player) -> rightmost.
    const right = [
      ...mk(),
      { type: 'pon', actor: 0, target: 1, pai: '5p', consumed: ['5p', '5p'] } as MjaiEvent,
    ]
    expect(stateAt(right, 2).seats[0].melds[0].calledIndex).toBe(2)
    // Daiminkan from across puts the called tile second of four.
    const kan = [
      ...mk(),
      {
        type: 'daiminkan',
        actor: 0,
        target: 2,
        pai: '5p',
        consumed: ['5p', '5p', '5p'],
      } as MjaiEvent,
    ]
    const m = stateAt(kan, 2).seats[0].melds[0]
    expect(m.calledIndex).toBe(1)
    expect(m.tiles).toHaveLength(4)
    // Daiminkan from right puts it last.
    const kanRight = [
      ...mk(),
      {
        type: 'daiminkan',
        actor: 0,
        target: 1,
        pai: '5p',
        consumed: ['5p', '5p', '5p'],
      } as MjaiEvent,
    ]
    expect(stateAt(kanRight, 2).seats[0].melds[0].calledIndex).toBe(3)
  })

  it('records riichi, deducts the stick and applies winning deltas', () => {
    const events: MjaiEvent[] = [
      startGame,
      startKyoku([backs(13), backs(13), backs(13), backs(13)]),
      { type: 'reach', actor: 2, pai: '3p' },
      { type: 'dahai', actor: 2, pai: '3p', tsumogiri: false },
      { type: 'reach_accepted', actor: 2 },
      { type: 'hora', actor: 3, target: 2, deltas: [0, 0, -8000, 8000] },
    ]
    const afterReach = stateAt(events, 4)
    expect(afterReach.seats[2].riichi).toBe(true)
    expect(afterReach.seats[2].score).toBe(24000)
    expect(afterReach.round?.kyotaku).toBe(1)
    expect(afterReach.seats[2].river[0].riichi).toBe(true)

    const afterHora = stateAt(events, 5)
    expect(afterHora.seats[2].score).toBe(16000)
    expect(afterHora.seats[3].score).toBe(33000)
    expect(afterHora.result).toEqual({
      kind: 'hora',
      winners: [{ actor: 3, target: 2 }],
    })
    expect(afterHora.round?.kyotaku).toBe(0)
  })

  it('marks a called discard and moves consumed tiles into a chi meld', () => {
    const ourHand = [
      '4m', '5m', '1p', '1p', '1p', '2p', '3p', '4p', '5p', '6p', '7p', '8p', '9p',
    ]
    const events: MjaiEvent[] = [
      startGame,
      startKyoku([ourHand, backs(13), backs(13), backs(13)]),
      { type: 'dahai', actor: 3, pai: '3m', tsumogiri: false },
      { type: 'chi', actor: 0, target: 3, pai: '3m', consumed: ['4m', '5m'] },
    ]
    const st = stateAt(events, 3)
    expect(st.seats[0].hand).toHaveLength(11)
    expect(st.seats[0].hand).not.toContain('4m')
    expect(st.seats[0].hand).not.toContain('5m')
    expect(st.seats[0].melds).toEqual([
      {
        kind: 'chi',
        tiles: ['3m', '4m', '5m'],
        calledTile: '3m',
        calledIndex: 0,
      },
    ])
    expect(st.seats[3].river[0].called).toBe(true)
  })

  it('upgrades a pon with kakan and handles ankan and dora reveals', () => {
    const ourHand = [
      '5m', '5m', '5m', '1p', '1p', '1p', '1p', '2p', '3p', '4p', '5p', '6p', '7p',
    ]
    const events: MjaiEvent[] = [
      startGame,
      startKyoku([ourHand, backs(13), backs(13), backs(13)]),
      { type: 'pon', actor: 0, target: 1, pai: '5m', consumed: ['5m', '5m'] },
      { type: 'kakan', actor: 0, pai: '5m', consumed: ['5m', '5m', '5m'] },
      { type: 'dora', dora_marker: '9s' },
      { type: 'ankan', actor: 0, consumed: ['1p', '1p', '1p', '1p'] },
    ]
    const afterKakan = stateAt(events, 3)
    expect(afterKakan.seats[0].melds).toHaveLength(1)
    expect(afterKakan.seats[0].melds[0]).toMatchObject({
      kind: 'kakan',
      tiles: ['5m', '5m', '5m', '5m'],
    })
    const afterDora = stateAt(events, 4)
    expect(afterDora.doraMarkers).toEqual(['1m', '9s'])
    const afterAnkan = stateAt(events, 5)
    expect(afterAnkan.seats[0].melds).toHaveLength(2)
    expect(afterAnkan.seats[0].melds[1]).toMatchObject({
      kind: 'ankan',
      tiles: ['1p', '1p', '1p', '1p'],
    })
    expect(afterAnkan.seats[0].hand).toHaveLength(6)
  })
})
