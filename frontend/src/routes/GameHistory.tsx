import { useEffect, useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import {
  ArrowDown,
  ArrowUp,
  History,
  RefreshCw,
  Trash2,
} from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { Switch } from '@/components/ui/switch'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { toast } from '@/components/ui/sonner'
import { deleteGame, listGames, openGame } from '@/lib/reviewApi'
import { platformLabel } from '@/lib/reviewFormat'
import type { HistoryGameSummary } from '@/types'

function formatDate(iso: string): string {
  const d = new Date(iso)
  return Number.isNaN(d.getTime()) ? iso : d.toLocaleString()
}

export function GameHistory() {
  const { t } = useTranslation()
  const [games, setGames] = useState<HistoryGameSummary[]>([])
  const [loading, setLoading] = useState(true)
  const [sortDesc, setSortDesc] = useState(true)
  const [hidePerfect, setHidePerfect] = useState(true)
  const [deleteId, setDeleteId] = useState<string | null>(null)
  const [deleting, setDeleting] = useState(false)

  const sortedGames = useMemo(() => {
    const time = (g: HistoryGameSummary) => {
      const t = new Date(g.started_at).getTime()
      return Number.isNaN(t) ? 0 : t
    }
    return [...games].sort((a, b) =>
      sortDesc
        ? time(b) - time(a) || b.id.localeCompare(a.id)
        : time(a) - time(b) || a.id.localeCompare(b.id),
    )
  }, [games, sortDesc])

  const visibleGames = useMemo(
    () =>
      sortedGames.filter(
        (g) =>
          !(
            hidePerfect &&
            g.match_rate != null &&
            g.match_rate >= 100
          ),
      ),
    [sortedGames, hidePerfect],
  )

  const refresh = async () => {
    setLoading(true)
    try {
      setGames(await listGames())
    } catch {
      toast.error(t('game_history.load_failed'))
    } finally {
      setLoading(false)
    }
  }

  useEffect(() => {
    // Mount-time load.
    // eslint-disable-next-line react-hooks/set-state-in-effect
    void refresh()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  const confirmDelete = async () => {
    if (!deleteId) return
    setDeleting(true)
    try {
      await deleteGame(deleteId)
      setGames((list) => list.filter((g) => g.id !== deleteId))
      toast.success(t('game_history.deleted'))
    } catch {
      toast.error(t('game_history.delete_failed'))
    } finally {
      setDeleting(false)
      setDeleteId(null)
    }
  }

  const open = (id: string) => {
    void openGame(id).catch(() => toast.error(t('game_history.load_failed')))
  }

  return (
    <div className="flex w-full flex-col gap-6 p-6">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <header>
          <h1 className="text-2xl font-semibold">{t('game_history.title')}</h1>
          <p className="text-sm text-muted-foreground">
            {t('game_history.description')}
          </p>
        </header>
        <div className="flex flex-wrap items-center gap-3">
          <label
            htmlFor="history-hide-perfect"
            className="flex cursor-pointer select-none items-center gap-2 text-xs text-muted-foreground"
          >
            <Switch
              id="history-hide-perfect"
              checked={hidePerfect}
              onCheckedChange={setHidePerfect}
              aria-label={t('game_history.hide_perfect')}
            />
            {t('game_history.hide_perfect')}
          </label>
          <Button
            variant="outline"
            size="sm"
            onClick={() => void refresh()}
            disabled={loading}
          >
            <RefreshCw />
            {t('common.refresh')}
          </Button>
        </div>
      </div>

      {loading && games.length === 0 ? (
        <p className="text-sm text-muted-foreground">{t('game_history.loading')}</p>
      ) : games.length === 0 ? (
        <Card>
          <CardContent className="flex flex-col items-center gap-2 py-12 text-center">
            <History className="size-8 text-muted-foreground" />
            <p className="text-sm font-medium">{t('game_history.empty_title')}</p>
            <p className="text-xs text-muted-foreground">
              {t('game_history.empty_desc')}
            </p>
          </CardContent>
        </Card>
      ) : visibleGames.length === 0 ? (
        <Card>
          <CardContent className="flex flex-col items-center gap-2 py-12 text-center">
            <History className="size-8 text-muted-foreground" />
            <p className="text-sm text-muted-foreground">
              {t('game_history.empty_filtered')}
            </p>
          </CardContent>
        </Card>
      ) : (
        <Card className="overflow-hidden py-0">
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>
                  <button
                    type="button"
                    onClick={() => setSortDesc((d) => !d)}
                    aria-label={t('game_history.sort_by_date')}
                    title={t('game_history.sort_by_date')}
                    className="inline-flex items-center gap-1 transition-colors hover:text-foreground"
                  >
                    {t('game_history.col_date')}
                    {sortDesc ? (
                      <ArrowDown className="size-3.5" />
                    ) : (
                      <ArrowUp className="size-3.5" />
                    )}
                  </button>
                </TableHead>
                <TableHead>{t('game_history.col_platform')}</TableHead>
                <TableHead>{t('game_history.col_result')}</TableHead>
                <TableHead>{t('game_history.col_match')}</TableHead>
                <TableHead>{t('game_history.col_similarity')}</TableHead>
                <TableHead className="w-[1%]" />
              </TableRow>
            </TableHeader>
            <TableBody>
              {visibleGames.map((g) => {
                const score =
                  g.our_seat != null && g.final_scores
                    ? g.final_scores[g.our_seat]
                    : undefined
                return (
                  <TableRow
                    key={g.id}
                    className="cursor-pointer"
                    onClick={() => open(g.id)}
                  >
                    <TableCell className="whitespace-nowrap">
                      {formatDate(g.started_at)}
                    </TableCell>
                    <TableCell>{platformLabel(g.platform, t)}</TableCell>
                    <TableCell
                      className={`whitespace-nowrap font-mono tabular-nums${
                        score != null && score < 0
                          ? ' text-red-500 dark:text-red-400'
                          : ''
                      }`}
                    >
                      {score != null ? Math.abs(score).toLocaleString() : '—'}
                    </TableCell>
                    <TableCell className="font-mono tabular-nums">
                      {g.match_rate != null
                        ? `${g.match_rate.toFixed(1)}%`
                        : '—'}
                    </TableCell>
                    <TableCell className="font-mono tabular-nums">
                      {g.similarity_rate != null
                        ? `${g.similarity_rate.toFixed(1)}%`
                        : '—'}
                    </TableCell>
                    <TableCell className="whitespace-nowrap">
                      <div className="flex items-center justify-end gap-1">
                        <Button
                          variant="ghost"
                          size="icon-sm"
                          aria-label={t('game_history.delete')}
                          title={t('game_history.delete')}
                          onClick={(e) => {
                            e.stopPropagation()
                            setDeleteId(g.id)
                          }}
                        >
                          <Trash2 className="text-destructive" />
                        </Button>
                      </div>
                    </TableCell>
                  </TableRow>
                )
              })}
            </TableBody>
          </Table>
        </Card>
      )}

      <Dialog
        open={deleteId !== null}
        onOpenChange={(open) => {
          if (!open && !deleting) setDeleteId(null)
        }}
      >
        <DialogContent>
          <DialogHeader>
            <DialogTitle>{t('game_history.delete_title')}</DialogTitle>
            <DialogDescription>{t('game_history.delete_desc')}</DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button
              variant="outline"
              onClick={() => setDeleteId(null)}
              disabled={deleting}
            >
              {t('common.cancel')}
            </Button>
            <Button
              variant="destructive"
              onClick={() => void confirmDelete()}
              disabled={deleting}
            >
              {deleting ? t('common.deleting') : t('common.delete')}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  )
}
