import { useCallback, useRef, useState } from 'react'

/**
 * Measures an element's client width with a callback ref + ResizeObserver.
 * `fallback` is used for the first paint and in environments without layout.
 */
export function useMeasuredWidth<T extends HTMLElement = HTMLDivElement>(
  fallback: number,
): [(node: T | null) => void, number] {
  const [width, setWidth] = useState(fallback)
  const observerRef = useRef<ResizeObserver | null>(null)

  const ref = useCallback(
    (node: T | null) => {
      observerRef.current?.disconnect()
      observerRef.current = null
      if (!node) return
      const measured = node.clientWidth
      if (measured > 0) setWidth(measured)
      if (typeof ResizeObserver !== 'undefined') {
        const ro = new ResizeObserver((entries) => {
          const w = entries[0]?.contentRect.width ?? node.clientWidth
          if (w > 0) setWidth(w)
        })
        ro.observe(node)
        observerRef.current = ro
      }
    },
    [],
  )

  return [ref, width]
}
