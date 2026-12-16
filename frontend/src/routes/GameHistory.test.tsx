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
    expect(screen.getByText('4p-test')).toBeTruthy()
    expect(screen.getByText('86.7%')).toBeTruthy()
    expect(screen.getByText('game_history.col_model')).toBeTruthy()
    expect(screen.queryByText('game_history.col_decisions')).toBeNull()
    fireEvent.click(platform)
    expect(reviewApi.openGame).toHaveBeenCalledWith(summary.id)
  })

  it('sorts by time when the date header is clicked', async () => {
    const older: HistoryGameSummary = {
      ...summary,
      id: '20261215-100000-000',
      started_at: '2026-12-15T10:00:00+09:00',
      model: 'model-old',
    }
    const newer: HistoryGameSummary = {
      ...summary,
      id: '20261216-100000-000',
      started_at: '2026-12-16T10:00:00+09:00',
      model: 'model-new',
    }
    vi.mocked(reviewApi.listGames).mockResolvedValue([older, newer])
    render(<GameHistory />)
    await screen.findAllByText('platform.riichi_city')
    const models = () =>
      screen.getAllByText(/^model-/).map((el) => el.textContent)
    expect(models()).toEqual(['model-new', 'model-old'])
    fireEvent.click(
      screen.getByRole('button', { name: 'game_history.sort_by_date' }),
    )
    expect(models()).toEqual(['model-old', 'model-new'])
  })

  it('hides the model column when no game has a model name', async () => {
    vi.mocked(reviewApi.listGames).mockResolvedValue([
      { ...summary, model: undefined },
    ])
    render(<GameHistory />)
    await screen.findByText('platform.riichi_city')
    expect(screen.queryByText('game_history.col_model')).toBeNull()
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

  it('shows the empty state when there are no games', async () => {
    vi.mocked(reviewApi.listGames).mockResolvedValue([])
    render(<GameHistory />)
    expect(await screen.findByText('game_history.empty_title')).toBeTruthy()
  })
})
