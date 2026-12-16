import { invoke } from '@/lib/tauri'
import type { HistoryGameDetail, HistoryGameSummary } from '@/types'

/** Typed wrappers for the review_* Tauri commands. */

export function listGames(): Promise<HistoryGameSummary[]> {
  return invoke<HistoryGameSummary[]>('review_list_games')
}

export function loadGame(id: string): Promise<HistoryGameDetail | null> {
  return invoke<HistoryGameDetail | null>('review_load_game', { id })
}

export function saveNote(id: string, step: number, text: string): Promise<void> {
  return invoke<void>('review_save_note', { id, step, text })
}

export function deleteGame(id: string): Promise<void> {
  return invoke<void>('review_delete_game', { id })
}

export function openGame(id: string): Promise<void> {
  return invoke<void>('review_open_game', { id })
}

export function reviewTarget(): Promise<string | null> {
  return invoke<string | null>('review_target')
}
