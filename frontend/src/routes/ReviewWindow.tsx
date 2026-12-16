import { useEffect, useMemo, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import {
  ArrowLeft,
  ArrowRight,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ChevronsLeft,
  ChevronsRight,
  History,
  Sparkles,
  StickyNote,
} from 'lucide-react'
import { Button } from '@/components/ui/button'
import { DecisionPanel, type NoteStatus } from '@/components/review/DecisionPanel'
import { ReplayBoard } from '@/components/review/ReplayBoard'
import { listen } from '@/lib/tauri'
import { loadGame, reviewTarget, saveNote } from '@/lib/reviewApi'
import { describeEvent, platformLabel, windLabel } from '@/lib/reviewFormat'
import {
  decisionSteps,
  deviationSteps,
  findMoveSteps,
  findRounds,
  nextInList,
  prevInList,
  roundAt,
  type ReviewRound,
} from '@/lib/reviewNavigation'
import { stateAt } from '@/lib/reviewState'
import type { HistoryGameDetail } from '@/types'

function formatDate(iso: string): string {
  const d = new Date(iso)
  return Number.isNaN(d.getTime()) ? iso : d.toLocaleString()
}

// The separate History review window (label `review`, 1600×900, fixed). Loads
// one recorded game and lets the user step through it round-by-round and
// move-by-move with the engine's live replies and per-step annotations.
// Mounted by main.tsx instead of the router.
export function ReviewWindow() {
  const { t } = useTranslation()
  const [targetId, setTargetId] = useState<string | null>(null)
  const [game, setGame] = useState<HistoryGameDetail | null>(null)
  const [loading, setLoading] = useState(true)
  const [loadError, setLoadError] = useState<string | null>(null)
  const [step, setStep] = useState(0)
  const [panelOpen, setPanelOpen] = useState(true)
  const [notes, setNotes] = useState<Record<string, string>>({})
  // The in-progress textarea edit is keyed by game+step so switching steps
  // falls back to that step's stored note without a reset effect.
  const [noteEdit, setNoteEdit] = useState<{ key: string; text: string } | null>(null)
  const [statusState, setStatusState] = useState<{
    key: string
    status: NoteStatus
  } | null>(null)

  // Which game to show: read once on mount (opening the window) and follow
  // `review-target` afterwards when another row is clicked in the main window.
  useEffect(() => {
    let cancelled = false
    const unlistens: Array<() => void> = []
    listen<string>('review-target', (id) => {
      if (!cancelled) setTargetId(id)
    }).then((u) => unlistens.push(u))
    reviewTarget()
      .then((id) => {
        if (cancelled) return
        if (id) setTargetId((prev) => prev ?? id)
        else setLoading(false)
      })
      .catch(() => {
        if (!cancelled) setLoading(false)
      })
    return () => {
      cancelled = true
      unlistens.forEach((u) => u())
    }
  }, [])

  useEffect(() => {
    if (!targetId) return
    let cancelled = false
    // eslint-disable-next-line react-hooks/set-state-in-effect
    setLoading(true)
    setLoadError(null)
    loadGame(targetId)
      .then((d) => {
        if (cancelled) return
        if (!d) {
          setGame(null)
          setLoadError('not_found')
          return
        }
        setGame(d)
        setNotes(d.notes ?? {})
        // Open at the first hand's deal rather than the bare start_game event.
        setStep(findRounds(d.events)[0]?.startStep ?? 0)
        setNoteEdit(null)
        setStatusState(null)
      })
      .catch(() => {
        if (!cancelled) {
          setGame(null)
          setLoadError('failed')
        }
      })
      .finally(() => {
        if (!cancelled) setLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [targetId])

  const gameId = game?.summary.id ?? ''
  const total = game?.events.length ?? 0
  const lastStep = Math.max(0, total - 1)

  const rounds = useMemo(() => (game ? findRounds(game.events) : []), [game])
  const moveSteps = useMemo(
    () => (game ? findMoveSteps(game.events) : []),
    [game],
  )
  const decSteps = useMemo(
    () => (game ? decisionSteps(game.decisions) : []),
    [game],
  )
  const devSteps = useMemo(
    () => (game ? deviationSteps(game.decisions) : []),
    [game],
  )
  const activeRound = useMemo(
    () => roundAt(rounds, step),
    [rounds, step],
  )

  const noteSteps = useMemo(
    () =>
      Object.keys(notes)
        .map((key) => Number(key))
        .filter(
          (n) => Number.isInteger(n) && n >= 0 && n <= lastStep,
        )
        .sort((a, b) => a - b),
    [notes, lastStep],
  )

  const prevMove = prevInList(moveSteps, step)
  const nextMove = nextInList(moveSteps, step)
  const prevDecision = prevInList(decSteps, step)
  const nextDecision = nextInList(decSteps, step)
  const prevDeviation = prevInList(devSteps, step)
  const nextDeviation = nextInList(devSteps, step)
  const prevNote = prevInList(noteSteps, step)
  const nextNote = nextInList(noteSteps, step)
  const roundStart = activeRound?.startStep ?? rounds[0]?.startStep ?? 0
  const roundEnd = activeRound?.endStep ?? lastStep
  const lastMove = moveSteps.length ? moveSteps[moveSteps.length - 1] : lastStep

  // Latest game/step for async note saves to check against when they resolve.
  const viewRef = useRef({ gameId, step })
  useEffect(() => {
    viewRef.current = { gameId, step }
  }, [gameId, step])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const el = e.target as HTMLElement | null
      if (
        el &&
        (el.tagName === 'TEXTAREA' ||
          el.tagName === 'INPUT' ||
          el.tagName === 'SELECT' ||
          el.isContentEditable)
      ) {
        return
      }
      if (!game) return
      if (e.key === 'ArrowLeft') {
        if (prevMove !== null) setStep(prevMove)
        e.preventDefault()
      } else if (e.key === 'ArrowRight') {
        if (nextMove !== null) setStep(nextMove)
        e.preventDefault()
      } else if (e.key === 'Home') {
        setStep(roundStart)
        e.preventDefault()
      } else if (e.key === 'End') {
        setStep(lastMove)
        e.preventDefault()
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [game, prevMove, nextMove, roundStart, lastMove])

  const replay = useMemo(
    () => (game ? stateAt(game.events, step) : null),
    [game, step],
  )
  const decision = useMemo(
    () => game?.decisions.find((d) => d.step === step),
    [game, step],
  )
  const eventSummary = useMemo(
    () => (game ? describeEvent(game.events[step], game.summary.names, t) : ''),
    [game, step, t],
  )

  const noteKey = gameId ? `${gameId}:${step}` : ''
  const noteDraft =
    noteEdit && noteEdit.key === noteKey
      ? noteEdit.text
      : (notes[String(step)] ?? '')
  const noteStatus: NoteStatus =
    statusState && statusState.key === noteKey ? statusState.status : 'idle'

  const commitNote = async () => {
    if (!game) return
    const id = game.summary.id
    const currentStep = step
    const key = noteKey
    const submitted = noteDraft
    const trimmed = submitted.trim()
    const existing = notes[String(currentStep)] ?? ''
    if (trimmed === existing) {
      setNoteEdit(null)
      if (statusState?.key === key) setStatusState(null)
      return
    }
    setStatusState({ key, status: 'saving' })
    try {
      await saveNote(id, currentStep, submitted)
      if (viewRef.current.gameId === id) {
        setNotes((prev) => {
          const next = { ...prev }
          if (trimmed) next[String(currentStep)] = trimmed
          else delete next[String(currentStep)]
          return next
        })
        setNoteEdit((cur) => (cur && cur.key === key && cur.text === submitted ? null : cur))
        if (viewRef.current.step === currentStep) {
          setStatusState(null)
        }
      }
    } catch {
      if (viewRef.current.gameId === id && viewRef.current.step === currentStep) {
        setStatusState({ key, status: 'error' })
      }
    }
  }

  if (loading) {
    return (
      <div className="flex h-screen w-screen items-center justify-center bg-background text-sm text-muted-foreground">
        {t('game_history.review.loading')}
      </div>
    )
  }

  if (!game || !replay) {
    const message =
      loadError === 'not_found'
        ? t('game_history.review.not_found')
        : loadError === 'failed'
          ? t('game_history.review.load_failed')
          : t('game_history.review.empty')
    return (
      <div className="flex h-screen w-screen items-center justify-center gap-2 bg-background text-sm text-muted-foreground">
        <History className="size-4" />
        {message}
      </div>
    )
  }

  const summary = game.summary
  const ourScore =
    summary.our_seat != null && summary.final_scores
      ? summary.final_scores[summary.our_seat]
      : undefined
  const roundLabel = (r: ReviewRound) =>
    `${t('game_history.review.round', {
      wind: windLabel(r.bakaze, t),
      kyoku: r.kyoku,
    })}${
      r.honba > 0
        ? ` · ${t('game_history.review.honba', { count: r.honba })}`
        : ''
    }`

  const controls = (
    <>
      <Button
        variant="outline"
        size="sm"
        className="w-14 px-0"
        onClick={() => setStep(roundStart)}
        disabled={!activeRound || step === activeRound.startStep}
        aria-label={t('game_history.review.start_of_round')}
        title={t('game_history.review.start_of_round')}
      >
        <ChevronsLeft />
      </Button>
      <Button
        variant="outline"
        size="sm"
        className="w-14 px-0"
        onClick={() => prevDeviation !== null && setStep(prevDeviation)}
        disabled={prevDeviation === null}
        aria-label={t('game_history.review.prev_deviation')}
        title={t('game_history.review.prev_deviation')}
      >
        <ArrowLeft />
        <span className="text-xs font-bold leading-none">?</span>
      </Button>
      <Button
        variant="outline"
        size="sm"
        className="w-14 px-0"
        onClick={() => prevNote !== null && setStep(prevNote)}
        disabled={prevNote === null}
        aria-label={t('game_history.review.prev_note')}
        title={t('game_history.review.prev_note')}
      >
        <ArrowLeft />
        <StickyNote />
      </Button>
      <Button
        variant="outline"
        size="sm"
        className="w-14 px-0"
        onClick={() => prevDecision !== null && setStep(prevDecision)}
        disabled={prevDecision === null}
        aria-label={t('game_history.review.prev_decision')}
        title={t('game_history.review.prev_decision')}
      >
        <ArrowLeft />
        <Sparkles />
      </Button>
      <Button
        variant="outline"
        size="sm"
        className="w-14 px-0"
        onClick={() => prevMove !== null && setStep(prevMove)}
        disabled={prevMove === null}
        aria-label={t('game_history.review.prev_move')}
        title={t('game_history.review.prev_move')}
      >
        <ArrowLeft />
      </Button>
      <Button
        variant="outline"
        size="sm"
        className="w-14 px-0"
        onClick={() => nextMove !== null && setStep(nextMove)}
        disabled={nextMove === null}
        aria-label={t('game_history.review.next_move')}
        title={t('game_history.review.next_move')}
      >
        <ArrowRight />
      </Button>
      <Button
        variant="outline"
        size="sm"
        className="w-14 px-0"
        onClick={() => nextDecision !== null && setStep(nextDecision)}
        disabled={nextDecision === null}
        aria-label={t('game_history.review.next_decision')}
        title={t('game_history.review.next_decision')}
      >
        <ArrowRight />
        <Sparkles />
      </Button>
      <Button
        variant="outline"
        size="sm"
        className="w-14 px-0"
        onClick={() => nextNote !== null && setStep(nextNote)}
        disabled={nextNote === null}
        aria-label={t('game_history.review.next_note')}
        title={t('game_history.review.next_note')}
      >
        <ArrowRight />
        <StickyNote />
      </Button>
      <Button
        variant="outline"
        size="sm"
        className="w-14 px-0"
        onClick={() => nextDeviation !== null && setStep(nextDeviation)}
        disabled={nextDeviation === null}
        aria-label={t('game_history.review.next_deviation')}
        title={t('game_history.review.next_deviation')}
      >
        <ArrowRight />
        <span className="text-xs font-bold leading-none">?</span>
      </Button>
      <Button
        variant="outline"
        size="sm"
        className="w-14 px-0"
        onClick={() => setStep(roundEnd)}
        disabled={!activeRound || step >= roundEnd}
        aria-label={t('game_history.review.end_of_round')}
        title={t('game_history.review.end_of_round')}
      >
        <ChevronsRight />
      </Button>
    </>
  )

  return (
    <div className="flex h-screen w-screen flex-col overflow-hidden bg-background text-foreground">
      <header className="flex shrink-0 items-center gap-4 border-b border-border px-4 py-2.5">
        <div className="flex min-w-0 items-center gap-2">
          <History className="size-4 shrink-0 text-muted-foreground" />
          <div className="flex min-w-0 flex-col">
            <span className="truncate text-sm font-medium">
              {platformLabel(summary.platform, t)} · {formatDate(summary.started_at)}
            </span>
            <span className="truncate text-[11px] text-muted-foreground">
              {summary.model ?? summary.bot}
              {summary.match_rate != null && (
                <>
                  {' · '}
                  {t('game_history.review.match_rate', {
                    rate: summary.match_rate.toFixed(1),
                  })}
                </>
              )}
              {summary.similarity_rate != null && (
                <>
                  {' · '}
                  {t('game_history.review.similarity_rate', {
                    rate: summary.similarity_rate.toFixed(1),
                  })}
                </>
              )}
              {summary.our_rank != null && (
                <>
                  {' · '}
                  {t('game_history.rank_fmt', { rank: summary.our_rank })}
                </>
              )}
              {ourScore != null && (
                <span className="ml-1 font-mono tabular-nums">
                  {ourScore.toLocaleString()}
                </span>
              )}
            </span>
          </div>
        </div>

        <div className="ml-auto flex shrink-0 items-center gap-2">
          <span className="text-xs font-medium text-muted-foreground">
            {t('game_history.review.round_select')}
          </span>
          <span className="relative inline-flex items-center">
            <select
              value={activeRound ? String(activeRound.index) : ''}
              onChange={(e) => {
                const r = rounds[Number(e.target.value)]
                if (r) setStep(r.startStep)
              }}
              aria-label={t('game_history.review.round_select')}
              className="h-8 appearance-none rounded-md border border-input bg-background pl-2 pr-8 text-xs outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50"
            >
              {!activeRound && (
                <option value="" disabled>
                  {t('game_history.review.pre_round')}
                </option>
              )}
              {rounds.map((r) => (
                <option key={r.index} value={String(r.index)}>
                  {roundLabel(r)}
                </option>
              ))}
            </select>
            <ChevronDown className="pointer-events-none absolute right-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
          </span>
        </div>
      </header>

      <div className="flex min-h-0 flex-1 overflow-hidden">
        <div className="min-h-0 min-w-0 flex-1">
          <ReplayBoard state={replay} controls={controls} />
        </div>
        {panelOpen ? (
          <div className="relative flex w-[420px] shrink-0">
            <aside className="flex w-full flex-col overflow-y-auto border-l border-border p-4">
              <DecisionPanel
                game={game}
                step={step}
                decision={decision}
                eventSummary={eventSummary}
                note={noteDraft}
                noteStatus={noteStatus}
                onNoteChange={(text) => {
                  setNoteEdit({ key: noteKey, text })
                  if (statusState?.key === noteKey) setStatusState(null)
                }}
                onNoteCommit={() => void commitNote()}
              />
            </aside>
            <button
              type="button"
              onClick={() => setPanelOpen(false)}
              aria-label={t('game_history.review.hide_panel')}
              title={t('game_history.review.hide_panel')}
              className="absolute -left-3 top-1/2 z-10 flex h-10 w-6 -translate-y-1/2 items-center justify-center rounded-md border border-border bg-background text-muted-foreground shadow-sm transition-colors hover:bg-muted hover:text-foreground"
            >
              <ChevronRight className="size-4" />
            </button>
          </div>
        ) : (
          <button
            type="button"
            onClick={() => setPanelOpen(true)}
            aria-label={t('game_history.review.show_panel')}
            title={t('game_history.review.show_panel')}
            className="flex w-6 shrink-0 items-center justify-center border-l border-border bg-background text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
          >
            <ChevronLeft className="size-4" />
          </button>
        )}
      </div>
    </div>
  )
}
