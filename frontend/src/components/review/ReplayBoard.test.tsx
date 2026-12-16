import { describe, expect, it, vi } from 'vitest'
import { render } from '@testing-library/react'
import { ReplayBoard } from './ReplayBoard'
import type { ReplayState, RiverTile, SeatView } from '@/lib/reviewState'

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string) => key,
  }),
}))

vi.mock('@/components/review/TileImage', () => ({
  TileImage: ({
    seq,
    className,
  }: {
    seq: string
    className?: string
  }) => <span data-tile={seq} className={className} />,
}))

function seat(river: RiverTile[]): SeatView {
  return {
    hand: [],
    drawn: null,
    river,
    melds: [],
    score: 25000,
    riichi: false,
    riichiStage: false,
  }
}

function stateWithRiver(river: RiverTile[]): ReplayState {
  return {
    numPlayers: 4,
    ourSeat: 0,
    names: ['a', 'b', 'c', 'd'],
    round: { bakaze: 'E', kyoku: 1, honba: 0, kyotaku: 0, oya: 0 },
    doraMarkers: ['1m'],
    seats: [
      seat(river),
      seat([]),
      seat([]),
      seat([]),
    ],
    result: null,
    ended: false,
    draws: 0,
  }
}

describe('ReplayBoard river tiles', () => {
  it('shows both the sideways rotation and the orange dot on a tsumogiri riichi discard', () => {
    const { container } = render(
      <ReplayBoard
        state={stateWithRiver([
          {
            pai: '6s',
            tsumogiri: true,
            riichi: true,
            called: false,
          },
        ])}
      />,
    )
    const tile = container.querySelector('[data-tile="6s"]')
    expect(tile).not.toBeNull()
    const inner = tile?.parentElement
    expect(inner?.className).toContain('rotate-90')
    expect(tile?.className).not.toContain('opacity-25')
    const dotBacking = inner?.querySelector('.bg-amber-300')?.parentElement
    expect(dotBacking).not.toBeNull()
    // The dot stays in the tile's own top-right corner and is rotated along
    // with the tile group, ending up inside the bottom-right corner.
    expect(dotBacking?.className).toContain('top-1')
    expect(dotBacking?.className).toContain('right-0.5')
  })

  it('keeps the tsumogiri dot visible while dimming only a called tile image', () => {
    const { container } = render(
      <ReplayBoard
        state={stateWithRiver([
          {
            pai: '5p',
            tsumogiri: true,
            riichi: false,
            called: true,
          },
        ])}
      />,
    )
    const tile = container.querySelector('[data-tile="5p"]')
    expect(tile?.className).toContain('opacity-25')
    const inner = tile?.parentElement
    expect(inner?.className).not.toContain('opacity-25')
    const dotBacking = inner?.querySelector('.bg-amber-300')?.parentElement
    expect(dotBacking).not.toBeNull()
    expect(dotBacking?.className).toContain('top-1')
    expect(dotBacking?.className).toContain('right-0.5')
  })
})
