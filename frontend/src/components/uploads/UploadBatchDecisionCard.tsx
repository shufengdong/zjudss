import { useEffect, useMemo, useRef, useState } from 'react'
import { useRequestGate } from '../../hooks/useRequestGate'
import { selectableCandidateIds } from '../../hooks/useUploadBatches'
import type { CandidateDecision, ReplacementAction, UploadBatchActions, UploadBatchView } from '../../types'

const rssIdentifier = (value: string) => {
  const normalized = value.normalize('NFKD').replace(/[^A-Za-z0-9_]+/g, '_').replace(/^_+|_+$/g, '') || 'resource'
  return /^[A-Za-z_]/.test(normalized) ? normalized : `_${normalized}`
}

const defaultDecision = (candidate: UploadBatchView['candidates'][number]): CandidateDecision => ({
  candidateId: candidate.id,
  purpose: candidate.purpose ?? 'data_resource',
  selected: candidate.evidence?.hidden === true ? false : candidate.selected,
  tableName: rssIdentifier(candidate.proposedAlias ?? candidate.displayName),
  displayName: candidate.displayName,
  alias: rssIdentifier(candidate.proposedAlias ?? candidate.displayName),
})

const diagnosticMessages = (value: unknown): string[] => {
  const items = Array.isArray(value)
    ? value
    : value && typeof value === 'object' && Array.isArray((value as { errors?: unknown }).errors)
      ? (value as { errors: unknown[] }).errors
      : []
  return items.flatMap((item) => item && typeof item === 'object' && typeof (item as { message?: unknown }).message === 'string'
    ? [(item as { message: string }).message]
    : [])
}

export default function UploadBatchDecisionCard({ batch, actions, notify }: {
  batch: UploadBatchView
  actions?: UploadBatchActions
  notify: (text: string) => void
}) {
  const { begin, isCurrent, invalidate } = useRequestGate()
  // 案例按整套输入切换，选择、用途和 alias 必须保持服务端投影；普通上传才允许逐项编辑。
  const isCase = batch.sourceKind === 'case'
  const caseDetails = batch.diagnostics as { caseProjection?: { title?: string }; caseSwitch?: { retiringResources?: { id: string; displayName: string; normalizedAlias: string }[]; previousCase?: { batchId: number; title?: string } } } | null
  const retiring = caseDetails?.caseSwitch?.retiringResources ?? []
  const [decisions, setDecisions] = useState<CandidateDecision[]>(() => batch.candidates.map(defaultDecision))
  const [busy, setBusy] = useState(false)
  const syncedBatch = useRef({id:batch.id,sessionId:batch.sessionId,revision:batch.revision})
  useEffect(() => { invalidate(); setBusy(false) }, [batch.id, batch.sessionId, invalidate])
  useEffect(() => {
    const synced=syncedBatch.current
    if (!busy && (synced.id!==batch.id || synced.sessionId!==batch.sessionId || synced.revision!==batch.revision)) {
      syncedBatch.current={id:batch.id,sessionId:batch.sessionId,revision:batch.revision}
      setDecisions(batch.candidates.map(defaultDecision))
    }
  }, [batch.id, batch.sessionId, batch.revision, batch.candidates, busy])
  const selectable = useMemo(() => selectableCandidateIds(batch.candidates), [batch.candidates])
  const diagnostics = useMemo(() => diagnosticMessages(batch.diagnostics), [batch.diagnostics])
  const selected = decisions.filter((item) => item.selected && selectable.includes(item.candidateId)).length
  const act = async (work: (current: () => boolean) => Promise<unknown>) => {
    const ticket = begin()
    setBusy(true)
    try { await work(() => isCurrent(ticket)) } catch (cause) {
      if (isCurrent(ticket)) notify(cause instanceof Error ? cause.message : '批次操作失败')
    } finally { if (isCurrent(ticket)) setBusy(false) }
  }
  const publish = async (current: () => boolean, replacementAction?: ReplacementAction) => {
    await actions!.updateCandidates(batch.id, decisions)
    if (!current()) return
    const result = await actions!.confirm(batch.id, decisions, replacementAction) as { status?: string; diagnostics?: { message?: string }[] } | undefined
    if (!current() || result === undefined) return
    // HTTP 成功也可能返回带诊断的失败批次；案例成功提示以领域状态为准。
    if (isCase && result?.status && result.status !== 'confirmed') {
      notify(result.diagnostics?.[0]?.message ?? '案例切换失败，当前模型和资源保持不变')
      return
    }
    notify(isCase ? '案例已切换，模型版本已激活' : replacementAction === 'replace' ? '资源已覆盖' : replacementAction === 'save_as_new' ? '已另存为新资源' : replacementAction === 'cancel' ? '已取消替换' : '上传内容已确认')
  }
  const update = (id: string, patch: Partial<CandidateDecision>) => setDecisions((values) => values.map((value) => value.candidateId === id ? { ...value, ...patch } : value))

  return <section className="rounded-xl border border-blue-200 bg-blue-50 p-3 text-xs" aria-label={`上传批次 ${batch.id}`}>
    <div className="flex items-center"><h3 className="font-semibold">上传批次 #{batch.id}</h3><span className="ml-auto">{batch.status}</span></div>
    <p className="mt-1 text-slate-600">模型：{batch.modelPublishStatus} · 数据：{batch.resourcePublishStatus}</p>
    {diagnostics.length > 0 && <div role="alert" className="mt-2 rounded bg-red-50 p-2 text-red-700">{diagnostics.map((message) => <p key={message}>{message}</p>)}</div>}
    {isCase && <div className="mt-2 rounded border border-amber-200 bg-amber-50 p-2">
      <p className="font-semibold">切换当前会话案例{caseDetails?.caseProjection?.title ? `：${caseDetails.caseProjection.title}` : ''}</p>
      {caseDetails?.caseSwitch?.previousCase && <p>上一案例：{caseDetails.caseSwitch.previousCase.title ?? `批次 #${caseDetails.caseSwitch.previousCase.batchId}`}</p>}
      <p>将替换 {retiring.length} 个上一案例的配套数据资源。</p>
      {retiring.length > 0 && <details><summary>查看将替换的资源</summary><ul>{retiring.map(resource => <li key={resource.id}>{resource.displayName}（{resource.normalizedAlias}）</li>)}</ul></details>}
      <p>确认后整体替换当前模型和上一案例的配套数据，创建或复用模型版本并自动激活。</p>
      <p>当前草稿及上一案例的参数修改将被替换；历史模型版本、运行和结果保留。自行上传的数据保留，重名时阻止切换。</p>
      <p>切换失败时保持原案例可用。</p>
    </div>}
    {batch.status === 'awaiting_parse_settings' && <button type="button" disabled={busy || !actions} onClick={() => void act(() => actions!.updateParseSettings(batch.id, { encoding: 'utf-8', headerRow: 0, decimal: '.' }))} className="mt-2 rounded border bg-white px-2 py-1">使用默认解析设置</button>}
    {!isCase && batch.candidates.length > 0 && <label className="mt-2 flex gap-2 border-b border-blue-200 pb-2">
      <input type="checkbox" checked={selectable.length > 0 && selected === selectable.length} onChange={(event) => setDecisions((values) => values.map((value) => selectable.includes(value.candidateId) ? { ...value, selected: event.target.checked } : value))} />
      <span>全选可见工作表</span>
    </label>}
    {batch.candidates.map((candidate) => {
      const decision = decisions.find((value) => value.candidateId === candidate.id) ?? defaultDecision(candidate)
      const hidden = candidate.evidence?.hidden === true
      return <div key={candidate.id} className={`mt-2 rounded bg-white p-2 ${hidden ? 'opacity-60' : ''}`}>
        <div className="flex items-center gap-2">
          <input aria-label={`选择 ${candidate.displayName}`} disabled={isCase} type="checkbox" checked={decision.selected} onChange={(event) => update(candidate.id, { selected: event.target.checked })} />
          <span className="min-w-0 flex-1 truncate">{candidate.displayName}{candidate.sheetName ? ` · ${candidate.sheetName}` : ''}</span>
          {hidden && <span>隐藏 sheet</span>}
        </div>
        <label className="mt-2 flex items-center gap-2">用途
          <select disabled={isCase} aria-label={`${candidate.displayName}用途`} value={decision.purpose} onChange={(event) => update(candidate.id, { purpose: event.target.value as CandidateDecision['purpose'] })} className="rounded border px-2 py-1">
            <option value="model_table">模型表</option><option value="data_resource">数据文件</option><option value="skip">跳过</option>
          </select>
        </label>
        <label className="mt-2 flex items-center gap-2">alias
          <input
            aria-label={`${candidate.displayName}${candidate.sheetName ? ` · ${candidate.sheetName}` : ''} alias`}
            value={decision.alias ?? decision.tableName ?? ''}
            disabled={isCase || !decision.selected || decision.purpose === 'skip'}
            onChange={(event) => update(candidate.id, { alias: event.target.value, tableName: event.target.value })}
            className="min-w-0 flex-1 rounded border px-2 py-1 font-mono"
          />
        </label>
      </div>
    })}
    {batch.replacementResourceId && <pre className="mt-3 max-h-32 overflow-auto whitespace-pre-wrap rounded border border-amber-200 bg-amber-50 p-2">{JSON.stringify(batch.candidates.map((candidate) => candidate.evidence), null, 2)}</pre>}
    {['awaiting_purpose', 'ready_to_confirm', 'partially_confirmed', 'failed'].includes(batch.status) && (batch.replacementResourceId
      ? <div className="mt-3 flex flex-wrap gap-2">
        <button type="button" disabled={busy || !actions} onClick={() => void act(current => publish(current, 'replace'))} className="rounded bg-brand-500 px-3 py-1 text-white">覆盖当前资源</button>
        <button type="button" disabled={busy || !actions} onClick={() => void act(current => publish(current, 'save_as_new'))} className="rounded border bg-white px-3 py-1">另存为新资源</button>
        <button type="button" disabled={busy || !actions} onClick={() => void act(current => publish(current, 'cancel'))} className="rounded border bg-white px-3 py-1">取消替换</button>
      </div>
      : <div className="mt-3 flex gap-2">
        <button type="button" disabled={busy || !actions} onClick={() => void act(current => publish(current))} className="rounded bg-brand-500 px-3 py-1 text-white">{isCase ? '确认切换案例' : '确认用途并发布'}</button>
        <button type="button" disabled={busy || !actions} onClick={() => void act(() => actions!.discard(batch.id))} className="rounded border bg-white px-3 py-1">抛弃</button>
      </div>)}
  </section>
}
