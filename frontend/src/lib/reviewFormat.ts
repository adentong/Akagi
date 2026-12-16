import type { MjaiEvent, PlatformKind } from '@/types'

type Translate = (key: string, opts?: Record<string, unknown>) => string

const WIND_KEYS: Record<string, string> = {
  E: 'game_history.review.wind_E',
  S: 'game_history.review.wind_S',
  W: 'game_history.review.wind_W',
  N: 'game_history.review.wind_N',
}

/** Localized wind name for a tile-suit wind letter (`E`/`S`/`W`/`N`). */
export function windLabel(bakaze: string, t: Translate): string {
  const key = WIND_KEYS[bakaze]
  return key ? t(key) : bakaze
}

/** Localized platform name for a recorded game's `PlatformKind`. */
export function platformLabel(kind: PlatformKind, t: Translate): string {
  const key =
    kind === 'RiichiCity'
      ? 'riichi_city'
      : kind === 'HoloMahjong'
        ? 'holo_mahjong'
        : kind.toLowerCase()
  return t(`platform.${key}`, { defaultValue: kind })
}

export function seatName(names: string[], seat: number, fallback: string): string {
  return names[seat] || fallback
}

/** One-line description of an mjai event for the review window's step header. */
export function describeEvent(
  ev: MjaiEvent | undefined,
  names: string[],
  t: Translate,
): string {
  if (!ev) return ''
  const name = (a: number) =>
    seatName(names, a, t('game_history.review.seat_fallback', { seat: a + 1 }))
  const R = (key: string, opts?: Record<string, unknown>) =>
    t(`game_history.review.${key}`, opts)
  switch (ev.type) {
    case 'start_game':
      return R('event_start_game')
    case 'start_kyoku':
      return R('event_start_kyoku')
    case 'end_kyoku':
      return R('event_end_kyoku')
    case 'end_game':
      return R('event_end_game')
    case 'tsumo':
      return R('event_tsumo', { name: name(ev.actor) })
    case 'dahai':
      return R('event_dahai', { name: name(ev.actor), pai: ev.pai })
    case 'chi':
      return R('event_chi', { name: name(ev.actor) })
    case 'pon':
      return R('event_pon', { name: name(ev.actor) })
    case 'daiminkan':
      return R('event_daiminkan', { name: name(ev.actor) })
    case 'ankan':
      return R('event_ankan', { name: name(ev.actor) })
    case 'kakan':
      return R('event_kakan', { name: name(ev.actor) })
    case 'kita':
      return R('event_kita', { name: name(ev.actor) })
    case 'reach':
      return R('event_reach', { name: name(ev.actor) })
    case 'reach_accepted':
      return R('event_reach_accepted')
    case 'dora':
      return R('event_dora')
    case 'hora':
      return R('event_hora', { name: name(ev.actor) })
    case 'ryukyoku':
      return R('event_ryukyoku')
    case 'none':
      return R('event_none')
  }
}
