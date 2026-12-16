import { beforeEach, describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { GameHistory } from './GameHistory'
import * as reviewApi from '@/lib/reviewApi'
import type { HistoryGameSummary } from '@/types'

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string) => key,
  }),
}))

vi.mock('@/lib/reviewApi', () => ({
  listGames: vi.fn(),
  deleteGame: vi.fn(),
  openGame: vi.fn(),
}))

vi.mock('@/components/ui/sonner', () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}))

const summary: HistoryGameSummary = {
  id: '20261215-193512-123',
  started_at: '2026-12-15T19:35:12+09:00',
  ended_at: '2026-12-15T19:50:00+09:00',
  platform: 'RiichiCity',
  num_players: 4,
  our_seat: 2,
  names: ['a', 'b', 'c', 'd'],
  final_scores: [30000, 25000, 25000, 20000],
  final_ranks: [1, 2, 3, 4],
  our_rank: 3,
  bot: 'akagi-native',
  model: '4p-test',
  match_rate: 86.7,
  similarity_rate: 88.9,
  event_count: 10,
  decision_count: 4,
}

describe('GameHistory', () => {
  beforeEach(() => {
    vi.mocked(reviewApi.listGames).mockReset().mockResolvedValue([summary])
    vi.mocked(reviewApi.deleteGame).mockReset().mockResolvedValue(undefined)
    vi.mocked(reviewApi.openGame).mockReset().mockResolvedValue(undefined)
  })

  it('shows recorded games and opens one when clicked', async () => {
    render(<GameHistory />)
    const platform = await screen.findByText('platform.riichi_city')
    expect(screen.getByText('25,000')).toBeTruthy()
    expect(screen.getByText('86.7%')).toBeTruthy()
    expect(screen.getByText('88.9%')).toBeTruthy()
    expect(screen.getByText('game_history.col_similarity')).toBeTruthy()
    expect(screen.queryByText('game_history.col_model')).toBeNull()
    expect(screen.queryByText('4p-test')).toBeNull()
    expect(screen.queryByText('game_history.open')).toBeNull()
    expect(screen.queryByText('game_history.col_decisions')).toBeNull()
    fireEvent.click(platform)
    expect(reviewApi.openGame).toHaveBeenCalledWith(summary.id)
  })

  it('shows negative scores without a sign in red', async () => {
    vi.mocked(reviewApi.listGames).mockResolvedValue([
      {
        ...summary,
        final_scores: [30000, 25000, -1500, 20000],
      },
    ])
    render(<GameHistory />)
    const score = await screen.findByText('1,500')
    expect(score.className).toContain('text-red-500')
    expect(screen.queryByText('-1,500')).toBeNull()
  })

  it('sorts by time when the date header is clicked', async () => {
    const older: HistoryGameSummary = {
      ...summary,
      id: '20261215-100000-000',
      started_at: '2026-12-15T10:00:00+09:00',
      match_rate: 66.7,
      similarity_rate: undefined,
    }
    const newer: HistoryGameSummary = {
      ...summary,
      id: '20261216-100000-000',
      started_at: '2026-12-16T10:00:00+09:00',
      match_rate: 77.7,
      similarity_rate: undefined,
    }
    vi.mocked(reviewApi.listGames).mockResolvedValue([older, newer])
    render(<GameHistory />)
    await screen.findAllByText('platform.riichi_city')
    const rates = () =>
      screen.getAllByText(/^\d+\.\d%$/).map((el) => el.textContent)
    expect(rates()).toEqual(['77.7%', '66.7%'])
    fireEvent.click(
      screen.getByRole('button', { name: 'game_history.sort_by_date' }),
    )
    expect(rates()).toEqual(['66.7%', '77.7%'])
  })

  it('deletes a game after confirmation', async () => {
    render(<GameHistory />)
    await screen.findByText('platform.riichi_city')

    fireEvent.click(
      screen.getByRole('button', { name: 'game_history.delete' }),
    )
    expect(screen.getByText('game_history.delete_title')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'common.delete' }))

    await waitFor(() =>
      expect(reviewApi.deleteGame).toHaveBeenCalledWith(summary.id),
    )
    await waitFor(() =>
      expect(screen.queryByText('platform.riichi_city')).toBeNull(),
    )
  })

  it('excludes 100% match games by default and shows them when disabled', async () => {
    const perfect: HistoryGameSummary = {
      ...summary,
      id: '20261216-100000-000',
      started_at: '2026-12-16T10:00:00+09:00',
      match_rate: 100,
      similarity_rate: 100,
    }
    const imperfect: HistoryGameSummary = {
      ...summary,
      id: '20261215-100000-000',
      started_at: '2026-12-15T10:00:00+09:00',
      match_rate: 86.7,
      similarity_rate: 88.9,
    }
    vi.mocked(reviewApi.listGames).mockResolvedValue([perfect, imperfect])
    render(<GameHistory />)
    await screen.findByText('86.7%')
    expect(screen.queryAllByText('100.0%')).toHaveLength(0)
    const toggle = screen.getByRole('switch', {
      name: 'game_history.hide_perfect',
    })
    expect(toggle.getAttribute('aria-checked')).toBe('true')
    fireEvent.click(toggle)
    await waitFor(() =>
      expect(screen.getAllByText('100.0%').length).toBeGreaterThan(0),
    )
  })

  it('shows the filtered-empty state when every game is 100%', async () => {
    vi.mocked(reviewApi.listGames).mockResolvedValue([
      { ...summary, match_rate: 100 },
    ])
    render(<GameHistory />)
    expect(
      await screen.findByText('game_history.empty_filtered'),
    ).toBeTruthy()
  })

  it('shows the empty state when there are no games', async () => {
    vi.mocked(reviewApi.listGames).mockResolvedValue([])
    render(<GameHistory />)
    expect(await screen.findByText('game_history.empty_title')).toBeTruthy()
  })
})
