import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { deleteDataResource, listDataResources, previewDataResourceDeletion } from '../../api/client'
import DataResourcePanel from './DataResourcePanel'

vi.mock('../../api/client', () => ({
  listDataResources: vi.fn(), getDataResource: vi.fn(), getDataResourceRows: vi.fn(),
  downloadDataResource: vi.fn(), previewDataResourceDeletion: vi.fn(), deleteDataResource: vi.fn(),
}))

const make = (overrides: Record<string, unknown>) => ({
  id: 'r', sessionId: 's', displayName: '数据', alias: 'data', status: 'live', declaredSchemaRef: null,
  sourceKind: 'upload', schema: [{ name: 'id', dtype: 'Utf8', nullable: false }], schemaHash: 'schema',
  contentHash: 'content', rowCount: 2, sizeBytes: 20, originalAvailable: false, sourceBatchId: null,
  sourceModelVersionId: null, replacedByResourceId: null, lineage: {}, createdAtMs: 1, ...overrides,
})

describe('DataResourcePanel', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    vi.mocked(listDataResources).mockResolvedValue({ resources: [
      make({ id: 'para', displayName: '潮流参数', alias: 'para', declaredSchemaRef: 'frames.para', rowCount: 1, sourceKind: 'case' }),
      make({ id: 'curve', displayName: '负荷曲线', alias: 'load_curve', rowCount: 24, originalAvailable: true }),
    ], nextCursor: null })
  })

  it('shows para as an ordinary resource and only offers parameter editing for a struct-compatible single row', async () => {
    render(<DataResourcePanel sessionId="s" batches={[]} notify={vi.fn()} onChanged={vi.fn()} />)
    const para = (await screen.findByText('潮流参数')).closest('article')!
    expect(within(para).getByText(/alias: para/)).toBeInTheDocument()
    expect(within(para).getByText(/frames\.para/)).toBeInTheDocument()
    expect(within(para).getByRole('button', { name: '修改参数' })).toBeInTheDocument()
    const curve = screen.getByText('负荷曲线').closest('article')!
    expect(within(curve).queryByRole('button', { name: '修改参数' })).not.toBeInTheDocument()
    expect(within(curve).getByRole('button', { name: '下载原文件' })).toBeInTheDocument()
  })

  it('loads deletion impact before requiring explicit confirmation', async () => {
    vi.mocked(previewDataResourceDeletion).mockResolvedValue({
      impactToken: 'token', resourceId: 'curve', displayName: '负荷曲线', alias: 'load_curve', sizeBytes: 20,
      pendingConfigurationCount: 1, frozenReferenceCount: 2, historicalReferenceCount: 3, expiresAtMs: 10,
    })
    vi.mocked(deleteDataResource).mockResolvedValue({ resourceId: 'curve', tombstone: {} })
    render(<DataResourcePanel sessionId="s" batches={[]} notify={vi.fn()} onChanged={vi.fn()} />)
    const curve = (await screen.findByText('负荷曲线')).closest('article')!
    fireEvent.click(within(curve).getByRole('button', { name: '删除' }))
    expect(await screen.findByRole('dialog', { name: '删除数据文件' })).toHaveTextContent('1 个未确认配置')
    expect(deleteDataResource).not.toHaveBeenCalled()
    fireEvent.click(screen.getByRole('button', { name: '确认删除' }))
    await waitFor(() => expect(deleteDataResource).toHaveBeenCalledWith('curve', 'token'))
  })

  it('refreshes deletion impact after a stale token and retries with the new token', async () => {
    const preview = (impactToken:string,pendingConfigurationCount:number) => ({
      impactToken, resourceId: 'curve', displayName: '负荷曲线', alias: 'load_curve', sizeBytes: 20,
      pendingConfigurationCount, frozenReferenceCount: 2, historicalReferenceCount: 3, expiresAtMs: 10,
    })
    vi.mocked(previewDataResourceDeletion).mockResolvedValueOnce(preview('old-token',1)).mockResolvedValueOnce(preview('new-token',4))
    vi.mocked(deleteDataResource).mockRejectedValueOnce(new Error('删除影响已变化')).mockResolvedValueOnce({ resourceId: 'curve', tombstone: {} })
    render(<DataResourcePanel sessionId="s" batches={[]} notify={vi.fn()} onChanged={vi.fn()} />)
    const curve = (await screen.findByText('负荷曲线')).closest('article')!
    fireEvent.click(within(curve).getByRole('button', { name: '删除' }))
    expect(await screen.findByRole('dialog',{name:'删除数据文件'})).toHaveTextContent('1 个未确认配置')
    fireEvent.click(screen.getByRole('button',{name:'确认删除'}))
    expect(await screen.findByRole('alert')).toHaveTextContent('删除影响已变化')
    await waitFor(()=>expect(screen.getByRole('dialog',{name:'删除数据文件'})).toHaveTextContent('4 个未确认配置'))
    fireEvent.click(screen.getByRole('button',{name:'确认删除'}))
    await waitFor(()=>expect(deleteDataResource).toHaveBeenLastCalledWith('curve','new-token'))
  })

  it('requires one of the three explicit actions for a replacement batch', async () => {
    const actions = {
      updateParseSettings: vi.fn(), updateCandidates: vi.fn().mockResolvedValue(undefined),
      confirm: vi.fn().mockResolvedValue(undefined), discard: vi.fn(), addBatch: vi.fn(), watch: vi.fn(),
    }
    render(<DataResourcePanel sessionId="s" batches={[{
      id: 'batch', sessionId: 's', clientBatchId: 'client', sourceKind: 'upload', replacementResourceId: 'curve',
      status: 'ready_to_confirm', modelPublishStatus: 'not_applicable', resourcePublishStatus: 'ready',
      parseSettings: {}, diagnostics: [], reservedBytes: 10, expiresAtMs: 10, revision: 2,
      candidates: [{ id: 'candidate', displayName: 'new.csv', proposedAlias: 'load_curve', purpose: 'data_resource', evidence: { rowCountBefore: 24, rowCountAfter: 48 }, selected: true }],
    }]} actions={actions} notify={vi.fn()} onChanged={vi.fn()} />)
    fireEvent.click(await screen.findByRole('button', { name: '另存为新资源' }))
    await waitFor(() => expect(actions.confirm).toHaveBeenCalledWith('batch', expect.any(Array), 'save_as_new'))
  })

  it('keeps case imports out while retaining ordinary upload decisions', async () => {
    const actions = {
      updateParseSettings: vi.fn(), updateCandidates: vi.fn().mockResolvedValue(undefined),
      confirm: vi.fn().mockResolvedValue(undefined), discard: vi.fn(), addBatch: vi.fn(), watch: vi.fn(),
    }
    const shared = {
      sessionId: 's', status: 'ready_to_confirm' as const, modelPublishStatus: 'ready' as const,
      resourcePublishStatus: 'ready' as const, parseSettings: {}, diagnostics: [], reservedBytes: 10,
      expiresAtMs: 10, revision: 1,
      candidates: [{ id: 'candidate', displayName: 'load.csv', proposedAlias: 'load', purpose: 'data_resource' as const, evidence: {}, selected: true }],
    }
    render(<DataResourcePanel sessionId="s" batches={[
      { ...shared, id: 'case-batch', clientBatchId: 'case-client', sourceKind: 'case' },
      { ...shared, id: 'upload-batch', clientBatchId: 'upload-client', sourceKind: 'upload' },
    ]} actions={actions} notify={vi.fn()} onChanged={vi.fn()} />)
    expect(screen.queryByRole('region', { name: '上传批次 case-batch' })).not.toBeInTheDocument()
    expect(screen.getByRole('region', { name: '上传批次 upload-batch' })).toBeInTheDocument()
  })
})

it('continues publishing a batch after its candidate revision refreshes', async () => {
  const {uploadBatch}=await import('../../test/fixtures')
  let resolve!: (value: unknown) => void
  const batch=uploadBatch({sessionId:'s'})
  const actions={updateParseSettings:vi.fn(),updateCandidates:vi.fn().mockReturnValue(new Promise(done=>{resolve=done})),confirm:vi.fn().mockResolvedValue({status:'confirmed'}),discard:vi.fn(),addBatch:vi.fn(),watch:vi.fn()}
  const props={sessionId:'s',actions,notify:vi.fn(),onChanged:vi.fn()}
  const opened=render(<DataResourcePanel {...props} batches={[batch]} />)
  fireEvent.click(screen.getByRole('button',{name:'确认用途并发布'}))
  opened.rerender(<DataResourcePanel {...props} batches={[{...batch,revision:batch.revision+1}]} />)
  await act(async()=>resolve({}))
  expect(actions.confirm).toHaveBeenCalledWith('12',[],undefined)
})
