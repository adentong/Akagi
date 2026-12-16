import { useTranslation } from 'react-i18next'
import { Check, Sparkles } from 'lucide-react'
import { TileImage } from '@/components/review/TileImage'
import { describeEvent } from '@/lib/reviewFormat'
import { mjaiToMahgen } from '@/lib/tileIdx'
import { cn } from '@/lib/utils'
import type { HistoryGameDetail, MjaiEvent, ReviewDecision } from '@/types'

export type NoteStatus = 'idle' | 'saving' | 'error'

type Props = {
  game: HistoryGameDetail
  step: number
  decision: ReviewDecision | undefined
  eventSummary: string
  note: string
  noteStatus: NoteStatus
  onNoteChange: (text: string) => void
  onNoteCommit: () => void
}

const TILE_HEIGHT = 24

function eventTiles(ev: MjaiEvent): string[] | null {
  switch (ev.type) {
    case 'dahai':
      return [ev.pai]
    case 'chi':
    case 'pon':
    case 'daiminkan':
    case 'kakan':
      return [ev.pai, ...ev.consumed]
    case 'ankan':
      return [...ev.consumed]
    case 'kita':
      return [ev.pai ?? 'N']
    default:
      return null
  }
}

function TileRun({ tiles }: { tiles: string[] }) {
  return (
    <span className="inline-flex items-center">
      {tiles.map((tile, i) => (
        <TileImage
          key={i}
          seq={mjaiToMahgen([tile])}
          height={TILE_HEIGHT}
        />
      ))}
    </span>
  )
}

function ChosenActions({
  chosen,
  names,
  t,
}: {
  chosen: MjaiEvent[]
  names: string[]
  t: (key: string, opts?: Record<string, unknown>) => string
}) {
  return (
    <>
      {chosen.map((ev, i) => {
        if (ev.type === 'reach') {
          return (
            <span
              key={i}
              className="rounded bg-red-500/15 px-1.5 py-0.5 text-xs font-medium text-red-600 dark:text-red-400"
            >
              {t('game_history.review.riichi')}
            </span>
          )
        }
        const tiles = eventTiles(ev)
        if (tiles) {
          return <TileRun key={i} tiles={tiles} />
        }
        return (
          <span key={i} className="text-xs text-muted-foreground">
            {describeEvent(ev, names, t)}
          </span>
        )
      })}
    </>
  )
}

export function DecisionPanel({
  game,
  step,
  decision,
  eventSummary,
  note,
  noteStatus,
  onNoteChange,
  onNoteCommit,
}: Props) {
  const { t } = useTranslation()

  return (
    <div className="flex flex-col gap-4">
      <div className="flex items-center gap-2 rounded-lg border border-primary/40 bg-primary/10 px-3 py-2 shadow-sm">
        <span className="shrink-0 rounded-md bg-primary px-1.5 py-0.5 text-[10px] font-bold uppercase tracking-wider text-primary-foreground">
          {t('game_history.review.move_label')}
        </span>
        <span className="min-w-0 flex-1 text-sm font-medium leading-snug">
          {eventSummary}
        </span>
      </div>

      {decision && (
        <>
          <section className="flex flex-col gap-2">
            <h2 className="flex items-center gap-1.5 text-xs font-semibold uppercase tracking-wider text-muted-foreground">
              <Sparkles className="size-3.5" />
              {t('game_history.review.decision_title')}
            </h2>

            <div className="flex flex-col gap-3">
              <div className="flex flex-col gap-1.5">
                <span className="text-[11px] font-medium uppercase tracking-wider text-muted-foreground">
                  {t('game_history.review.played')}
                </span>
                <div className="flex min-h-7 flex-wrap items-center gap-1.5">
                  {decision.preempted ? (
                    <span className="text-sm text-muted-foreground">
                      {t('game_history.review.preempted')}
                    </span>
                  ) : decision.chosen.length === 0 ? (
                    <span className="text-sm text-muted-foreground">
                      {t('game_history.review.passed')}
                    </span>
                  ) : (
                    <ChosenActions
                      chosen={decision.chosen}
                      names={game.summary.names}
                      t={t}
                    />
                  )}
                </div>
              </div>

              {decision.replies.map((reply, ri) => {
                const chosenIdx = (() => {
                  if (decision.preempted) return null
                  if (decision.chosen.some((ev) => ev.type === 'reach')) {
                    const reachIdx = reply.items.findIndex(
                      (item) =>
                        item.type === 'reach' ||
                        item.label.toLowerCase() === 'riichi',
                    )
                    if (reachIdx >= 0) return reachIdx
                  }
                  return decision.chosen_index[ri] ?? null
                })()
                return (
                  <div
                    key={ri}
                    className="flex flex-col gap-2 rounded-lg border border-border p-2.5"
                  >
                    <span className="text-xs font-medium text-muted-foreground">
                      {reply.title ?? t('game_history.review.reply_fallback')}
                    </span>
                    <ol className="flex flex-col gap-1">
                      {reply.items.map((item, ii) => {
                        const chosen = chosenIdx === ii
                        const prob =
                          item.prob == null
                            ? null
                            : Math.max(0, Math.min(1, item.prob))
                        const pais = item.pais ?? []
                        return (
                          <li
                            key={ii}
                            className={cn(
                              'relative overflow-hidden rounded-md border px-2 py-1.5',
                              chosen
                                ? 'border-emerald-500/60 bg-emerald-500/10'
                                : 'border-border/70',
                            )}
                          >
                            {prob !== null && (
                              <div
                                className="absolute inset-y-0 left-0 bg-primary/10"
                                style={{ width: `${prob * 100}%` }}
                              />
                            )}
                            <div className="relative flex items-center gap-2">
                              <span className="w-4 shrink-0 text-[10px] text-muted-foreground">
                                {ii + 1}
                              </span>
                              {pais.length > 0 && <TileRun tiles={pais} />}
                              <span className="min-w-0 flex-1 truncate text-sm">
                                {item.label}
                              </span>
                              {chosen && (
                                <Check className="size-3.5 shrink-0 text-emerald-500" />
                              )}
                              {item.value && (
                                <span className="shrink-0 font-mono text-xs tabular-nums text-foreground/90">
                                  {item.value}
                                </span>
                              )}
                            </div>
                          </li>
                        )
                      })}
                    </ol>
                  </div>
                )
              })}
            </div>
          </section>

          <section className="flex flex-col gap-1.5">
            <div className="flex items-center justify-between">
              <label
                htmlFor="review-note"
                className="text-xs font-semibold uppercase tracking-wider text-muted-foreground"
              >
                {t('game_history.review.note')}
              </label>
              {noteStatus === 'saving' && (
                <span className="text-[11px] text-muted-foreground">
                  {t('common.saving')}
                </span>
              )}
              {noteStatus === 'error' && (
                <span className="text-[11px] text-destructive">
                  {t('game_history.review.note_failed')}
                </span>
              )}
            </div>
            <textarea
              id="review-note"
              value={note}
              onChange={(e) => onNoteChange(e.target.value)}
              onBlur={onNoteCommit}
              placeholder={t('game_history.review.note_placeholder')}
              rows={7}
              data-step={step}
              className="w-full resize-y rounded-lg border border-input bg-transparent px-3 py-2 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30"
            />
          </section>
        </>
      )}
    </div>
  )
}
