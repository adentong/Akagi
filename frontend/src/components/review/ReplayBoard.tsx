import type { ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import { TileImage } from '@/components/review/TileImage'
import { windLabel } from '@/lib/reviewFormat'
import { mjaiToMahgen } from '@/lib/tileIdx'
import { useMeasuredWidth } from '@/lib/useMeasuredWidth'
import { cn } from '@/lib/utils'
import type { MeldView, ReplayState, SeatView } from '@/lib/reviewState'

// In-game style replay table. Opponent hands/rivers live in full-square layers
// rotated around the board center so each player's row keeps its own local
// left/right orientation. Every hand is anchored to the left edge of a
// 13-tile footprint; the drawn tile sits right after the actual hand with a
// small gap, and calls are right-aligned in the row so neither moves the hand.
// Our own hand lives in a larger panel below the square board.

type Translate = (key: string, opts?: Record<string, unknown>) => string

const FELT =
  'bg-[radial-gradient(ellipse_at_center,_#14634e_0%,_#0b3d32_55%,_#072a23_100%)]'

const clamp = (value: number, min: number, max: number) =>
  Math.max(min, Math.min(max, value))

function tileSeq(tile: string): string {
  return mjaiToMahgen([tile])
}

/** A tile rotated 90° clockwise, occupying the visual box height × width. */
function SidewaysTile({ seq, height }: { seq: string; height: number }) {
  return (
    <span
      className="inline-flex shrink-0 items-center justify-center"
      style={{ width: height, height: height * 0.7 }}
    >
      <TileImage seq={seq} height={height} className="rotate-90" />
    </span>
  )
}

function MeldTiles({ meld, height }: { meld: MeldView; height: number }) {
  const hasAdded = meld.kind === 'kakan' && meld.tiles.length > 3
  const rowTiles = hasAdded ? meld.tiles.slice(0, 3) : meld.tiles
  const added = hasAdded ? meld.tiles[3] : null
  const ankan = meld.kind === 'ankan'
  return (
    <>
      {rowTiles.map((tile, ti) => {
        if (meld.calledIndex === ti) {
          return (
            <span
              key={ti}
              className="inline-flex shrink-0 flex-col items-center gap-0.5"
            >
              {added !== null && (
                <SidewaysTile seq={tileSeq(added)} height={height} />
              )}
              <SidewaysTile seq={tileSeq(tile)} height={height} />
            </span>
          )
        }
        // In an ankan the outer two tiles stay face-down; only the middle
        // pair is revealed.
        const concealed = ankan && (ti === 0 || ti === rowTiles.length - 1)
        return (
          <TileImage
            key={ti}
            seq={tileSeq(concealed ? '?' : tile)}
            height={height}
          />
        )
      })}
      {added !== null && meld.calledIndex === undefined && (
        <SidewaysTile seq={tileSeq(added)} height={height} />
      )}
    </>
  )
}

function handKeys(tiles: string[]): string[] {
  const seen = new Map<string, number>()
  return tiles.map((tile) => {
    const n = seen.get(tile) ?? 0
    seen.set(tile, n + 1)
    return `${tile}#${n}`
  })
}

const Z_INDEX: Record<string, number> = {
  E: 1,
  S: 2,
  W: 3,
  N: 4,
  P: 5,
  F: 6,
  C: 7,
}
const SUIT_ORDER: Record<string, number> = { m: 0, p: 1, s: 2 }

function tileSortKey(tile: string): [number, number] {
  if (!tile || tile === '?') return [4, 0]
  if (Z_INDEX[tile]) return [3, Z_INDEX[tile]]
  const isRed = tile.endsWith('r')
  const suit = isRed ? tile[tile.length - 2] : tile[tile.length - 1]
  const num = isRed ? 0 : parseInt(tile[0], 10)
  return [SUIT_ORDER[suit] ?? 4, num === 0 ? 5.5 : num]
}

function sortedTiles(tiles: string[]): string[] {
  return [...tiles].sort((a, b) => {
    const [sa, na] = tileSortKey(a)
    const [sb, nb] = tileSortKey(b)
    return sa - sb || na - nb
  })
}

function HandRow({
  view,
  isYou,
  height,
}: {
  view: SeatView
  isYou: boolean
  height: number
}) {
  const hasDrawn = view.drawn !== null
  const concealed = hasDrawn ? view.hand.slice(0, -1) : view.hand
  const shown = isYou ? sortedTiles(concealed) : concealed.map(() => '?')
  const keys = handKeys(shown)
  const drawnTile = hasDrawn ? (isYou ? (view.drawn as string) : '?') : null

  return (
    <div className="relative w-full">
      {/* 13-tile invisible sizer keeps the hand's left edge fixed. */}
      <div className="flex w-full justify-center">
        <div className="relative shrink-0">
          <div className="invisible flex" aria-hidden>
            {Array.from({ length: 13 }, (_, i) => (
              <TileImage key={i} seq="0z" height={height} />
            ))}
          </div>
          <div className="absolute inset-y-0 left-0 flex w-max items-center">
            {shown.map((tile, i) => (
              <TileImage
                key={keys[i]}
                seq={tileSeq(tile)}
                height={height}
              />
            ))}
            {drawnTile !== null && (
              <span
                className={cn(
                  'inline-flex shrink-0',
                  isYou ? 'ml-3' : 'ml-2',
                )}
              >
                <TileImage seq={tileSeq(drawnTile)} height={height} />
              </span>
            )}
          </div>
        </div>
      </div>
      {view.melds.length > 0 && (
        <div className="absolute inset-y-0 right-0 flex flex-row-reverse items-center gap-1">
          {view.melds.map((meld, i) => (
            <span
              key={i}
              className={cn(
                'inline-flex shrink-0 items-end rounded border p-0.5',
                meld.kind === 'ankan' || meld.kind === 'kakan'
                  ? 'border-white/25'
                  : 'border-emerald-300/50',
              )}
            >
              <MeldTiles meld={meld} height={height} />
            </span>
          ))}
        </div>
      )}
    </div>
  )
}

function RiverGrid({
  view,
  height,
}: {
  view: SeatView
  height: number
}) {
  if (view.river.length === 0) return null
  const rows: typeof view.river[] = []
  for (let i = 0; i < view.river.length; i += 6) {
    rows.push(view.river.slice(i, i + 6))
  }
  return (
    <div className="relative">
      {/* Invisible 6-tile row keeps the river's left edge fixed as if a full
          row were already there; discards fill from that left edge. */}
      <div className="invisible flex w-max gap-px" aria-hidden>
        {Array.from({ length: 6 }, (_, i) => (
          <TileImage
            key={i}
            seq="0z"
            height={height}
          />
        ))}
      </div>
      {/* The real river is anchored to the sizer's left/top. Each row is an
          independent left-aligned strip, so adding a rotated riichi tile only
          widens that row and never moves another row's discards. */}
      <div className="absolute left-0 top-0 flex w-max flex-col gap-px">
        {rows.map((row, ri) => (
          <div key={ri} className="flex w-max gap-px">
            {row.map((tile, i) => (
              <span
                key={i}
                className="inline-flex shrink-0 items-center justify-center rounded"
                style={tile.riichi ? { width: height, height } : undefined}
              >
                <span
                  className={cn(
                    'relative inline-flex',
                    tile.riichi && 'rotate-90',
                  )}
                >
                  <TileImage
                    seq={mjaiToMahgen([tile.pai])}
                    height={height}
                    className={cn(tile.called && 'opacity-25')}
                  />
                  {tile.tsumogiri && (
                    <span
                      aria-hidden
                      className="pointer-events-none absolute right-0.5 top-1 z-10 flex size-2.5 items-center justify-center rounded-full bg-black/45"
                    >
                      <span className="size-1.5 rounded-full bg-amber-300" />
                    </span>
                  )}
                </span>
              </span>
            ))}
          </div>
        ))}
      </div>
    </div>
  )
}

// A full-square layer rotated around the board center. In local coordinates
// every player sits at the bottom: hand row along the bottom edge, river just
// below the center square (towards the player). Rotating maps that onto each
// seat's side with the right tile orientation.
function SeatLayer({
  view,
  rotation,
  showHand,
  height,
}: {
  view: SeatView | undefined
  rotation: 0 | 90 | 180 | -90
  showHand: boolean
  height: number
}) {
  if (!view) return null
  const rot =
    rotation === 180
      ? 'rotate-180'
      : rotation === 90
        ? 'rotate-90'
        : rotation === -90
          ? '-rotate-90'
          : ''
  return (
    <div className={cn('absolute inset-0', rot)}>
      {showHand && (
        <div className="absolute bottom-[0.5%] left-[5%] right-[5%]">
          <HandRow view={view} isYou={false} height={height} />
        </div>
      )}
      {view.river.length > 0 && (
        <div className="absolute left-1/2 top-[69.2%] -translate-x-1/2">
          <RiverGrid view={view} height={height} />
        </div>
      )}
    </div>
  )
}

type CenterSeat = {
  wind: string | null
  name: string
  score: number
  isYou: boolean
  isDealer: boolean
  riichi: boolean
  riichiStage: boolean
}

const INFO_BOX_W = 156
const INFO_BOX_H = 44

function SeatInfoCell({ p, t }: { p: CenterSeat; t: Translate }) {
  return (
    <div
      className={cn(
        'flex h-full w-full flex-col justify-center gap-1 overflow-hidden rounded-lg border px-2 py-1 leading-none',
        p.isYou
          ? 'border-emerald-300/30 bg-emerald-400/10'
          : 'border-white/10 bg-white/[0.06]',
      )}
    >
      <div className="flex min-w-0 items-center gap-1.5 text-[11px]">
        {p.wind && (
          <span className="shrink-0 rounded bg-white/15 px-1.5 py-0.5 text-[10px] font-semibold leading-none text-white/90">
            {windLabel(p.wind, t)}
          </span>
        )}
        <span
          className={cn(
            'min-w-0 flex-1 truncate font-semibold',
            p.isYou ? 'text-emerald-200' : 'text-white',
          )}
        >
          {p.name}
        </span>
        {p.isYou && (
          <span className="shrink-0 rounded bg-emerald-400/20 px-1 py-0.5 text-[9px] font-medium leading-none text-emerald-200">
            {t('game_history.review.you')}
          </span>
        )}
      </div>
      <div className="relative flex h-4 items-center justify-center">
        {p.isDealer && (
          <span className="absolute left-0 rounded bg-amber-400/90 px-1 py-0.5 text-[9px] font-semibold leading-none text-amber-950">
            {t('game_history.review.dealer')}
          </span>
        )}
        <span className="font-mono text-sm font-bold tabular-nums">
          {p.score.toLocaleString()}
        </span>
        {(p.riichi || p.riichiStage) && (
          <span className="absolute right-0 rounded bg-red-500/30 px-1 py-0.5 text-[9px] font-semibold leading-none text-red-100">
            {t('game_history.review.riichi')}
          </span>
        )}
      </div>
    </div>
  )
}

// One of the four player boxes around the center square, rotated so it reads
// from that player's side of the table.
function EdgeInfoBox({
  p,
  t,
  side,
}: {
  p: CenterSeat | null
  t: Translate
  side: 'top' | 'right' | 'bottom' | 'left'
}) {
  if (!p) return null
  if (side === 'top' || side === 'bottom') {
    return (
      <div
        className={cn(
          'absolute left-1/2 -translate-x-1/2',
          side === 'top' ? 'top-1.5' : 'bottom-1.5',
        )}
        style={{ width: INFO_BOX_W, height: INFO_BOX_H }}
      >
        <div
          className="h-full w-full"
          style={{ transform: side === 'top' ? 'rotate(180deg)' : undefined }}
        >
          <SeatInfoCell p={p} t={t} />
        </div>
      </div>
    )
  }
  const rotation = side === 'left' ? 90 : -90
  return (
    <div
      className={cn(
        'absolute top-1/2 -translate-y-1/2',
        side === 'left' ? 'left-1.5' : 'right-1.5',
      )}
      style={{ width: INFO_BOX_H, height: INFO_BOX_W }}
    >
      <div
        className="absolute left-1/2 top-1/2"
        style={{
          width: INFO_BOX_W,
          height: INFO_BOX_H,
          transform: `translate(-50%, -50%) rotate(${rotation}deg)`,
        }}
      >
        <SeatInfoCell p={p} t={t} />
      </div>
    </div>
  )
}

function CenterInfo({
  state,
  t,
  players,
  boardWidth,
}: {
  state: ReplayState
  t: Translate
  players: {
    top: CenterSeat | null
    right: CenterSeat | null
    bottom: CenterSeat | null
    left: CenterSeat | null
  }
  boardWidth: number
}) {
  const round = state.round
  const wind = round ? windLabel(round.bakaze, t) : ''
  const roundLabel = round
    ? t('game_history.review.round', { wind, kyoku: round.kyoku })
    : null
  const tilesLeft = Math.max(
    0,
    (state.numPlayers === 3 ? 55 : 70) - state.draws,
  )
  // The dora row keeps its original scale even though the center square is
  // now smaller, so the indicator tiles do not shrink.
  const doraHeight = Math.round(
    clamp((24 * boardWidth * 0.42) / 210, 16, 30),
  )

  const resultText = (() => {
    if (!state.result) return null
    if (state.result.kind === 'ryukyoku') {
      return t('game_history.review.result_ryukyoku')
    }
    const nameOf = (seat: number) =>
      state.names[seat] ||
      t('game_history.review.seat_fallback', { seat: seat + 1 })
    return state.result.winners
      .map((w) =>
        w.actor === w.target
          ? t('game_history.review.result_hora', { name: nameOf(w.actor) })
          : t('game_history.review.result_hora_from', {
              name: nameOf(w.actor),
              target: nameOf(w.target),
            }),
      )
      .join(' / ')
  })()

  return (
    <div className="absolute left-1/2 top-1/2 aspect-square w-[38%] -translate-x-1/2 -translate-y-1/2 overflow-hidden rounded-2xl border border-white/15 bg-black/40 text-white shadow-lg">
      {/* Round, honba/sticks, dora indicators and remaining tiles centered. */}
      <div className="absolute inset-0 flex flex-col items-center justify-center gap-2 text-center leading-tight">
        {round && roundLabel && (
          <div className="flex flex-col items-center gap-1">
            <div className="text-2xl font-bold tracking-wide">{roundLabel}</div>
            <div className="text-xs font-medium text-white/80">
              {t('game_history.review.honba', { count: round.honba })}
              {round.kyotaku > 0
                ? ` · ${t('game_history.review.kyotaku', { count: round.kyotaku })}`
                : ''}
            </div>
          </div>
        )}

        <div className="flex flex-col items-center gap-1">
          <div className="flex items-center gap-0.5">
            {Array.from({ length: 5 }, (_, i) => {
              const marker = state.doraMarkers[i]
              return (
                <span key={i} className="inline-flex rounded">
                  <TileImage
                    seq={tileSeq(marker ?? '?')}
                    height={doraHeight}
                  />
                </span>
              )
            })}
          </div>
          <div className="flex items-center gap-1.5 text-xs text-white/75">
            <span>{t('game_history.review.tiles_left')}</span>
            <span className="font-mono text-lg font-semibold text-white tabular-nums">
              {tilesLeft}
            </span>
          </div>
        </div>

        {resultText && (
          <div className="max-w-[60%] break-words text-xs font-semibold text-emerald-200">
            {resultText}
          </div>
        )}
      </div>

      <EdgeInfoBox p={players.top} t={t} side="top" />
      <EdgeInfoBox p={players.right} t={t} side="right" />
      <EdgeInfoBox p={players.bottom} t={t} side="bottom" />
      <EdgeInfoBox p={players.left} t={t} side="left" />
    </div>
  )
}

function MyHandPanel({ view }: { view: SeatView | undefined }) {
  const [panelRef, panelWidth] = useMeasuredWidth<HTMLDivElement>(960)
  const tileHeight = Math.round(clamp((68 * panelWidth) / 960, 32, 76))
  if (!view) return null
  return (
    <div
      ref={panelRef}
      className={cn(
        'w-[960px] max-w-full shrink-0 rounded-2xl border border-emerald-700/60 px-2 py-1.5 shadow-inner',
        FELT,
      )}
    >
      <HandRow view={view} isYou height={tileHeight} />
    </div>
  )
}

export function ReplayBoard({
  state,
  controls,
}: {
  state: ReplayState
  controls?: ReactNode
}) {
  const { t } = useTranslation()
  const [boardRef, boardWidth] = useMeasuredWidth<HTMLDivElement>(700)
  const boardTileHeight =
    Math.round(clamp((42 * boardWidth) / 700, 20, 48)) + 4
  const num = state.seats.length
  const bottom = state.ourSeat ?? 0
  const round = state.round

  const seatAtRel = (rel: number): { seat: number; view: SeatView } | null => {
    if (!num) return null
    const seat = (bottom + rel) % num
    const view = state.seats[seat]
    return view ? { seat, view } : null
  }
  // Turn order: bottom (us) -> right -> top (4p only) -> left.
  const right = seatAtRel(1)
  const top = num === 4 ? seatAtRel(2) : null
  const left = seatAtRel(num - 1)
  const me = seatAtRel(0)

  const seatWind = (seat: number): string | null => {
    if (!round) return null
    const winds = num === 3 ? ['E', 'S', 'W'] : ['E', 'S', 'W', 'N']
    const offset = (seat - round.oya + winds.length) % winds.length
    return winds[offset] ?? null
  }

  const nameOf = (seat: number) =>
    state.names[seat] || t('game_history.review.seat_fallback', { seat: seat + 1 })

  const centerSeat = (
    rel: { seat: number; view: SeatView } | null,
  ): CenterSeat | null =>
    rel
      ? {
          wind: seatWind(rel.seat),
          name: nameOf(rel.seat),
          score: rel.view.score,
          isYou: rel.seat === bottom,
          isDealer: round?.oya === rel.seat,
          riichi: rel.view.riichi,
          riichiStage: rel.view.riichiStage,
        }
      : null

  const players = {
    top: centerSeat(top),
    right: centerSeat(right),
    left: centerSeat(left),
    bottom: centerSeat(me),
  }

  return (
    <div className="flex h-full min-h-0 w-full flex-col items-center gap-2 p-2">
      <div className="flex min-h-0 w-full flex-1 items-center justify-center">
        <div
          ref={boardRef}
          className={cn(
            'relative aspect-square h-full max-w-full overflow-hidden rounded-2xl border border-emerald-700/60 shadow-inner',
            FELT,
          )}
        >
          <SeatLayer
            view={me?.view}
            rotation={0}
            showHand={false}
            height={boardTileHeight}
          />
          <SeatLayer
            view={left?.view}
            rotation={90}
            showHand
            height={boardTileHeight}
          />
          <SeatLayer
            view={right?.view}
            rotation={-90}
            showHand
            height={boardTileHeight}
          />
          <SeatLayer
            view={top?.view}
            rotation={180}
            showHand
            height={boardTileHeight}
          />

          <CenterInfo
            state={state}
            t={t}
            players={players}
            boardWidth={boardWidth}
          />

          {controls && (
            <div className="absolute bottom-2 left-1/2 z-20 flex -translate-x-1/2 items-center gap-1.5">
              {controls}
            </div>
          )}
        </div>
      </div>

      <MyHandPanel view={me?.view} />
    </div>
  )
}
