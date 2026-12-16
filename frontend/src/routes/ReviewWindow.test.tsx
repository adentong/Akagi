import { beforeEach, describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { ReviewWindow } from './ReviewWindow'
import * as reviewApi from '@/lib/reviewApi'
import type { HistoryGameDetail } from '@/types'

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string) => key,
  }),
}))

vi.mock('@/lib/tauri', () => ({
  listen: vi.fn().mockResolvedValue(() => {}),
  invoke: vi.fn(),
}))

vi.mock('@/lib/reviewApi', () => ({
  reviewTarget: vi.fn(),
  loadGame: vi.fn(),
  saveNote: vi.fn(),
}))

// The review board renders tile images through a cached <img> component;
// tile rendering is not needed to test navigation and annotations.
vi.mock('@/components/review/TileImage', () => ({ TileImage: () => null }))

const detail: HistoryGameDetail = {
  summary: {
    id: '20261215-193512-123',
    started_at: '2026-12-15T19:35:12+09:00',
    ended_at: '2026-12-15T19:50:00+09:00',
    platform: 'Majsoul',
    num_players: 4,
    our_seat: 2,
    names: ['a', 'b', 'c', 'd'],
    final_scores: [30000, 25000, 25000, 20000],
    final_ranks: [1, 2, 3, 4],
    our_rank: 3,
    bot: 'akagi-native',
    match_rate: 86.7,
    similarity_rate: 88.9,
    event_count: 4,
    decision_count: 1,
  },
  events: [
    { type: 'start_game', names: ['a', 'b', 'c', 'd'], id: 2, num_players: 4 },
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
    { type: 'tsumo', actor: 2, pai: '3p' },
    { type: 'dahai', actor: 2, pai: '3p', tsumogiri: true },
  ],
  decisions: [
    {
      step: 2,
      replies: [
        {
          title: 'Akagi · test',
          action: { type: 'dahai', actor: 2, pai: '3p', tsumogiri: true },
          items: [
            { label: 'Discard', type: 'dahai', pais: ['3p'], prob: 0.9, value: '90%' },
            { label: 'Discard', type: 'dahai', pais: ['4p'], prob: 0.1, value: '10%' },
          ],
        },
      ],
      chosen: [{ type: 'dahai', actor: 2, pai: '3p', tsumogiri: true }],
      chosen_index: [0],
    },
  ],
  notes: { '2': 'old note' },
}

describe('ReviewWindow', () => {
  beforeEach(() => {
    vi.mocked(reviewApi.reviewTarget)
      .mockReset()
      .mockResolvedValue(detail.summary.id)
    vi.mocked(reviewApi.loadGame).mockReset().mockResolvedValue(detail)
    vi.mocked(reviewApi.saveNote).mockReset().mockResolvedValue(undefined)
  })

  it('steps through the game, shows the engine list and autosaves notes on blur', async () => {
    render(<ReviewWindow />)

    // Opens at the first round's deal; the decision sits on the next step.
    const nextDecision = await screen.findByRole('button', {
      name: 'game_history.review.next_decision',
    })
    // At the round's deal there is no decision yet, so the decision/note
    // sections are hidden.
    expect(
      screen.queryByPlaceholderText('game_history.review.note_placeholder'),
    ).toBeNull()

    fireEvent.click(nextDecision)
    expect(await screen.findByText('Akagi · test')).toBeTruthy()
    expect(screen.getAllByText('Discard')).toHaveLength(2)
    expect(screen.getByText('90%')).toBeTruthy()
    const note = screen.getByPlaceholderText(
      'game_history.review.note_placeholder',
    ) as HTMLTextAreaElement
    await waitFor(() => expect(note.value).toBe('old note'))

    fireEvent.change(note, { target: { value: 'new note' } })
    fireEvent.blur(note)
    await waitFor(() =>
      expect(reviewApi.saveNote).toHaveBeenCalledWith(detail.summary.id, 2, 'new note'),
    )

    // Next move lands on the discard: no decision panel sections or note.
    fireEvent.click(
      screen.getByRole('button', { name: 'game_history.review.next_move' }),
    )
    await waitFor(() =>
      expect(
        screen.queryByPlaceholderText('game_history.review.note_placeholder'),
      ).toBeNull(),
    )
    expect(screen.queryByText('game_history.review.decision_title')).toBeNull()
  })

  it('shows an empty state when no game is targeted', async () => {
    vi.mocked(reviewApi.reviewTarget).mockResolvedValue(null)
    render(<ReviewWindow />)
    expect(await screen.findByText('game_history.review.empty')).toBeTruthy()
  })
})
