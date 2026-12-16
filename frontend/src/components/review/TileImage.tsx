import { memo, useEffect, useState } from 'react'
import { Mahgen as MahgenRenderer } from 'mahgen'

// Cached tile renderer for the review window. The <mah-gen> web component
// spawns a fresh Worker for every render/attribute change, so a table full of
// river tiles and hands was creating dozens of workers and re-rendering full
// hand strips on every discard. Rendering each distinct tile sequence once
// through Mahgen.render and reusing the data URL as a plain <img> makes steps
// instant and removes the crossfade flash.

const cache = new Map<string, string>()
const inflight = new Map<string, Promise<string>>()

// Approximate tile width / height for the placeholder before the image loads.
const TILE_ASPECT = 0.7

const MAX_ACTIVE = 4
let active = 0
const queue: Array<() => void> = []

function pump(): void {
  while (active < MAX_ACTIVE) {
    const next = queue.shift()
    if (!next) return
    next()
  }
}

function limitedRender(seq: string): Promise<string> {
  return new Promise((resolve, reject) => {
    const run = () => {
      active += 1
      MahgenRenderer.render(seq, false)
        .then(
          (url) => {
            active -= 1
            pump()
            resolve(url)
          },
          (err) => {
            active -= 1
            pump()
            reject(err)
          },
        )
    }
    if (active < MAX_ACTIVE) run()
    else queue.push(run)
  })
}

function loadTileImage(seq: string): Promise<string> {
  const cached = cache.get(seq)
  if (cached) return Promise.resolve(cached)
  let pending = inflight.get(seq)
  if (!pending) {
    pending = limitedRender(seq)
      .then((url) => {
        cache.set(seq, url)
        inflight.delete(seq)
        return url
      })
      .catch((err) => {
        inflight.delete(seq)
        throw err
      })
    inflight.set(seq, pending)
  }
  return pending
}

type Props = {
  seq: string
  /** Rendered height in CSS px; width follows the tile image aspect ratio. */
  height: number
  className?: string
}

export const TileImage = memo(function TileImage({
  seq,
  height,
  className,
}: Props) {
  const [loaded, setLoaded] = useState<{ seq: string; url: string } | null>(
    null,
  )

  useEffect(() => {
    if (!seq || cache.has(seq)) return
    let cancelled = false
    loadTileImage(seq)
      .then((url) => {
        if (!cancelled) setLoaded({ seq, url })
      })
      .catch(() => {
        /* leave the placeholder if the sequence is invalid */
      })
    return () => {
      cancelled = true
    }
  }, [seq])

  if (!seq) return null
  const src = cache.get(seq) ?? (loaded?.seq === seq ? loaded.url : null)
  if (src) {
    return (
      <img
        src={src}
        alt=""
        draggable={false}
        className={className}
        style={{
          height,
          width: 'auto',
          maxWidth: 'none',
          maxHeight: 'none',
          display: 'block',
          flexShrink: 0,
        }}
      />
    )
  }
  return (
    <span
      aria-hidden
      className={className}
      style={{
        display: 'inline-block',
        height,
        width: height * TILE_ASPECT,
        flexShrink: 0,
      }}
    />
  )
})
