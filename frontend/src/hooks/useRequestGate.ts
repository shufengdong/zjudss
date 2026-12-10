import { useCallback, useEffect, useRef } from 'react'

export interface RequestTicket {
  generation: number
  signal: AbortSignal
}

export function useRequestGate() {
  const generation = useRef(0)
  const controller = useRef<AbortController | null>(null)

  // abort 不能保证调用方停止处理已完成的响应；代次同时隔离旧响应的后续状态写入。
  const invalidate = useCallback(() => {
    generation.current += 1
    controller.current?.abort()
    controller.current = null
  }, [])

  const begin = useCallback((): RequestTicket => {
    invalidate()
    const next = new AbortController()
    controller.current = next
    return { generation: generation.current, signal: next.signal }
  }, [invalidate])

  // 调用方在成功、失败和 finally 写状态前都需检查；此 hook 不拥有领域状态。
  const isCurrent = useCallback((ticket: RequestTicket) => (
    generation.current === ticket.generation && !ticket.signal.aborted
  ), [])

  useEffect(() => invalidate, [invalidate])
  return { begin, isCurrent, invalidate }
}
