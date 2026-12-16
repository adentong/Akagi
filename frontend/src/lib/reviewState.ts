import type { MjaiEvent } from '@/types'

/**
 * Rebuilds the board state shown in the review window from the recorded mjai
 * event stream. Pure and deterministic: `stateAt(events, step)` replays
 * `events[0..=step]`.
 *
 * Opponents' concealed tiles are `?` in the stream (they are never on the
 * wire); their hands keep the right tile count as backs while our own hand
 * shows real tiles.
 */

export type RiverTile = {
  pai: string
  tsumogiri: boolean
  /** The discard that declared riichi. */
  riichi: boolean
  /** Claimed by another player (chi/pon/kan). */
  called: boolean
}

export type MeldView = {
  kind: 'chi' | 'pon' | 'daiminkan' | 'ankan' | 'kakan' | 'kita'
  tiles: string[]
  calledTile?: string
  /** Index in `tiles` of the called tile (rendered sideways). */
  calledIndex?: number
}

export type SeatView = {
  hand: string[]
  /** Last drawn tile when it is still held this turn (also last in `hand`). */
  drawn: string | null
  river: RiverTile[]
  melds: MeldView[]
  score: number
  /** Riichi accepted (the stick is down). */
  riichi: boolean
  /** Riichi declared, acceptance not yet seen. */
  riichiStage: boolean
}

export type HandResult =
  | { kind: 'hora'; winners: { actor: number; target: number }[] }
  | { kind: 'ryukyoku' }

export type ReplayState = {
  numPlayers: number
  ourSeat: number | null
  names: string[]
  round: { bakaze: string; kyoku: number; honba: number; kyotaku: number; oya: number } | null
  doraMarkers: string[]
  seats: SeatView[]
  result: HandResult | null
  ended: boolean
  /** Number of wall draws (`tsumo`) in the current hand. */
  draws: number
}

export function blankSeat(): SeatView {
  return {
    hand: [],
    drawn: null,
    river: [],
    melds: [],
    score: 0,
    riichi: false,
    riichiStage: false,
  }
}

export function initialState(): ReplayState {
  return {
    numPlayers: 4,
    ourSeat: null,
    names: [],
    round: null,
    doraMarkers: [],
    seats: [],
    result: null,
    ended: false,
    draws: 0,
  }
}

/** Board state after applying `events[0..=step]`. */
export function stateAt(events: MjaiEvent[], step: number): ReplayState {
  const st = initialState()
  const end = Math.min(step, events.length - 1)
  for (let i = 0; i <= end; i++) applyEvent(st, events[i])
  return st
}

/** Remove one tile from a hand; unknown tiles (`?`) stand in for concealed ones. */
function takeTile(hand: string[], pai: string, tsumogiri: boolean): string {
  if (tsumogiri && hand.length > 0) return hand.pop() as string
  let i = hand.indexOf(pai)
  if (i < 0) i = hand.indexOf('?')
  if (i < 0) i = hand.length - 1
  return i >= 0 ? (hand.splice(i, 1)[0] ?? pai) : pai
}

function sameTiles(a: string[], b: string[]): boolean {
  if (a.length !== b.length) return false
  const x = [...a].sort()
  const y = [...b].sort()
  return x.every((v, i) => v === y[i])
}

/**
 * Where the called tile sits in a meld row from the caller's perspective:
 * left player (previous seat) -> leftmost, across -> middle/second, right
 * player (next seat) -> rightmost.
 */
function calledSlot(
  actor: number,
  target: number,
  count: number,
  numPlayers: number,
): number {
  const delta = ((actor - target) % numPlayers + numPlayers) % numPlayers
  if (delta === 1) return 0
  if (delta === numPlayers - 1) return count - 1
  return Math.min(1, count - 1)
}

function insertCalled(
  consumed: string[],
  pai: string,
  slot: number,
): string[] {
  const tiles = [...consumed]
  tiles.splice(Math.max(0, Math.min(slot, tiles.length)), 0, pai)
  return tiles
}

function applyEvent(st: ReplayState, ev: MjaiEvent): void {
  switch (ev.type) {
    case 'start_game': {
      st.names = [...ev.names]
      st.ourSeat = ev.id ?? null
      st.numPlayers = ev.num_players ?? ev.names.length ?? 4
      st.seats = Array.from({ length: st.numPlayers }, blankSeat)
      st.round = null
      st.doraMarkers = []
      st.result = null
      st.ended = false
      break
    }
    case 'start_kyoku': {
      st.numPlayers = ev.num_players ?? st.numPlayers
      if (st.seats.length !== st.numPlayers) {
        st.seats = Array.from({ length: st.numPlayers }, blankSeat)
      }
      for (let i = 0; i < st.numPlayers; i++) {
        const seat = blankSeat()
        seat.hand = [...(ev.tehais[i] ?? [])]
        seat.score = ev.scores[i] ?? 0
        st.seats[i] = seat
      }
      st.round = {
        bakaze: ev.bakaze,
        kyoku: ev.kyoku,
        honba: ev.honba,
        kyotaku: ev.kyotaku,
        oya: ev.oya,
      }
      st.doraMarkers = [ev.dora_marker]
      st.result = null
      st.draws = 0
      break
    }
    case 'tsumo': {
      const seat = st.seats[ev.actor]
      if (seat) {
        seat.hand.push(ev.pai)
        seat.drawn = ev.pai
      }
      st.draws += 1
      break
    }
    case 'dahai': {
      const seat = st.seats[ev.actor]
      if (!seat) break
      takeTile(seat.hand, ev.pai, ev.tsumogiri)
      seat.drawn = null
      seat.river.push({
        pai: ev.pai,
        tsumogiri: ev.tsumogiri,
        riichi: seat.riichiStage,
        called: false,
      })
      seat.riichiStage = false
      break
    }
    case 'chi':
    case 'pon':
    case 'daiminkan': {
      const seat = st.seats[ev.actor]
      if (!seat) break
      for (const c of ev.consumed) takeTile(seat.hand, c, false)
      seat.drawn = null
      const count = ev.consumed.length + 1
      const slot = calledSlot(ev.actor, ev.target, count, st.numPlayers)
      seat.melds.push({
        kind: ev.type,
        tiles: insertCalled([...ev.consumed], ev.pai, slot),
        calledTile: ev.pai,
        calledIndex: slot,
      })
      const from = st.seats[ev.target]
      if (from) {
        for (let i = from.river.length - 1; i >= 0; i--) {
          if (!from.river[i].called && from.river[i].pai === ev.pai) {
            from.river[i].called = true
            break
          }
        }
      }
      break
    }
    case 'kakan': {
      const seat = st.seats[ev.actor]
      if (!seat) break
      takeTile(seat.hand, ev.pai, false)
      seat.drawn = null
      const idx = seat.melds.findIndex(
        (m) => m.kind === 'pon' && (sameTiles(m.tiles, ev.consumed) || m.tiles.includes(ev.pai)),
      )
      if (idx >= 0) {
        const old = seat.melds[idx]
        seat.melds[idx] = {
          kind: 'kakan',
          tiles: [...old.tiles, ev.pai],
          calledTile: old.calledTile,
          calledIndex: old.calledIndex,
        }
      } else {
        seat.melds.push({ kind: 'kakan', tiles: [ev.pai, ...ev.consumed] })
      }
      break
    }
    case 'ankan': {
      const seat = st.seats[ev.actor]
      if (!seat) break
      for (const c of ev.consumed) takeTile(seat.hand, c, false)
      seat.drawn = null
      seat.melds.push({ kind: 'ankan', tiles: [...ev.consumed] })
      break
    }
    case 'kita': {
      const seat = st.seats[ev.actor]
      if (!seat) break
      const tile = ev.pai ?? 'N'
      takeTile(seat.hand, tile, false)
      seat.drawn = null
      seat.melds.push({ kind: 'kita', tiles: [tile] })
      break
    }
    case 'dora': {
      st.doraMarkers.push(ev.dora_marker)
      break
    }
    case 'reach': {
      const seat = st.seats[ev.actor]
      if (seat) seat.riichiStage = true
      break
    }
    case 'reach_accepted': {
      const seat = st.seats[ev.actor]
      if (!seat) break
      seat.riichi = true
      seat.riichiStage = false
      seat.score -= 1000
      if (st.round) st.round.kyotaku += 1
      break
    }
    case 'hora': {
      if (ev.deltas) {
        const deltas = ev.deltas
        st.seats.forEach((s, i) => {
          s.score += deltas[i] ?? 0
        })
      }
      if (st.result?.kind === 'hora') {
        st.result.winners.push({ actor: ev.actor, target: ev.target })
      } else {
        st.result = { kind: 'hora', winners: [{ actor: ev.actor, target: ev.target }] }
      }
      if (st.round) st.round.kyotaku = 0
      break
    }
    case 'ryukyoku': {
      if (ev.deltas) {
        const deltas = ev.deltas
        st.seats.forEach((s, i) => {
          s.score += deltas[i] ?? 0
        })
      }
      st.result = { kind: 'ryukyoku' }
      break
    }
    case 'end_game': {
      st.ended = true
      break
    }
    default:
      break
  }
}
