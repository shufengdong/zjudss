import { act, renderHook, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { confirmUploadBatch, getUploadBatch, uploadBatchFiles } from '../api/client'
import { uploadBatch } from '../test/fixtures'
import { classifyUploads, selectableCandidateIds, useUploadBatches } from './useUploadBatches'

vi.mock('../api/client', () => ({
  getUploadBatch: vi.fn(), uploadBatchFiles: vi.fn(), uploadScript: vi.fn(),
  updateUploadCandidates: vi.fn(), updateUploadParseSettings: vi.fn(), confirmUploadBatch: vi.fn(),
  discardUploadBatch: vi.fn(),
}))

const durableBatch = (id: string, sessionId = 's') => uploadBatch({
  id,
  sessionId,
  clientBatchId: `client-${id}`,
  diagnostics: [],
  reservedBytes: 1,
})

beforeEach(() => vi.resetAllMocks())

describe('useUploadBatches', () => {

  it('classifies unified data/model inputs while keeping RSS scripts separate', () => {
    const files = [new File([''], 'model.dss'), new File([''], 'load.csv'), new File([''], 'run.rss'), new File([''], 'bad.exe')]
    const classified = classifyUploads(files)
    expect(classified.tabular.map(file => file.name)).toEqual(['model.dss', 'load.csv'])
    expect(classified.scripts.map(file => file.name)).toEqual(['run.rss'])
    expect(classified.unsupported.map(file => file.name)).toEqual(['bad.exe'])
  })

  it('keeps every dependency in an uploaded model directory inside one unified batch', () => {
    const entry=new File(['redirect settings.json'], 'model.dss'),manifest=new File(['{}'],'manifest.json'),script=new File(['x=1;'],'entry.rss')
    Object.defineProperty(entry,'webkitRelativePath',{value:'case.rssbundle/model.dss'})
    Object.defineProperty(manifest,'webkitRelativePath',{value:'case.rssbundle/manifest.json'})
    Object.defineProperty(script,'webkitRelativePath',{value:'case.rssbundle/entry.rss'})
    const classified=classifyUploads([entry,manifest,script])
    expect(classified.tabular.map(file=>file.name)).toEqual(['model.dss','manifest.json','entry.rss'])
    expect(classified.scripts).toEqual([])
    expect(classified.unsupported).toEqual([])
  })

  it('never includes hidden sheets in select-all', () => {
    expect(selectableCandidateIds([
      { id: 'visible', selected: true, evidence: {}, sheetName: 'visible' },
      { id: 'hidden', selected: false, evidence: { hidden: true }, sheetName: 'hidden' },
    ] as never)).toEqual(['visible'])
  })

  it('recovers durable batch ids and clears them when the session changes', async () => {
    vi.mocked(getUploadBatch).mockImplementation(async id => durableBatch(id, id === 'one' ? 's1' : 's2'))
    const { result, rerender } = renderHook(({ sessionId, ids }) => useUploadBatches(sessionId, null, vi.fn(), ids), {
      initialProps: { sessionId: 's1' as string | null, ids: ['one'] },
    })
    await waitFor(() => expect(result.current.batches.map(value => value.id)).toEqual(['one']))
    rerender({ sessionId: 's2', ids: ['two'] })
    await waitFor(() => expect(result.current.batches.map(value => value.id)).toEqual(['two']))
  })

  it('adds newly observed durable ids without clearing batches already accepted in the session', async () => {
    vi.mocked(uploadBatchFiles).mockResolvedValue(durableBatch('local'))
    vi.mocked(getUploadBatch).mockResolvedValue(durableBatch('durable'))
    const { result, rerender } = renderHook(({ids})=>useUploadBatches('s',null,vi.fn(),ids),{initialProps:{ids:[] as string[]}})
    await act(async()=>result.current.upload([new File(['id\n1'],'data.csv')]))
    expect(result.current.batches.map(value=>value.id)).toContain('local')
    rerender({ids:['durable']})
    await waitFor(()=>expect(result.current.batches.map(value=>value.id).sort()).toEqual(['durable','local']))
  })

  it('uploads all supported non-RSS files in one unified batch', async () => {
    vi.mocked(uploadBatchFiles).mockResolvedValue(durableBatch('new'))
    const { result } = renderHook(() => useUploadBatches('s', null, vi.fn(), []))
    await act(async () => result.current.upload([new File(['id\n1'], 'data.csv'), new File(['x'], 'case.dss')]))
    expect(uploadBatchFiles).toHaveBeenCalledTimes(1)
    expect(result.current.batches[0].id).toBe('new')
  })

  it('reuses the confirmation operation id when the same request is retried after a lost response', async () => {
    vi.mocked(confirmUploadBatch).mockRejectedValueOnce(new Error('network')).mockResolvedValueOnce({ uploadBatchId:'batch',status:'confirmed',modelStatus:'published',resourceStatus:'published',resources:[],diagnostics:[] })
    const { result } = renderHook(() => useUploadBatches('s', null, vi.fn(), []))
    const decisions = [{ candidateId:'candidate',purpose:'data_resource' as const,selected:true }]
    await expect(result.current.confirm('batch',decisions)).rejects.toThrow('network')
    await result.current.confirm('batch',decisions)
    const first=vi.mocked(confirmUploadBatch).mock.calls[0][1].clientOperationId,second=vi.mocked(confirmUploadBatch).mock.calls[1][1].clientOperationId
    expect(second).toBe(first)
  })
})

const deferred = <T,>() => {
  let resolve!: (value: T) => void
  let reject!: (cause: unknown) => void
  const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no })
  return { promise, resolve, reject }
}

it.each(['updateCandidates','updateParseSettings'] as const)('ignores %s responses from a previous session',async(action)=>{
  const api=await import('../api/client')
  const pending=deferred<ReturnType<typeof durableBatch>>()
  vi.mocked(action==='updateCandidates'?api.updateUploadCandidates:api.updateUploadParseSettings).mockReturnValueOnce(pending.promise)
  const changed=vi.fn()
  const {result,rerender}=renderHook(({sessionId})=>useUploadBatches(sessionId,null,changed,[]),{initialProps:{sessionId:'old'}})
  let request!:Promise<unknown>
  act(()=>{request=action==='updateCandidates'?result.current.updateCandidates('one',[]):result.current.updateParseSettings('one',{encoding:'utf-8',headerRow:0,decimal:'.'})})
  rerender({sessionId:'new'})
  await act(async()=>{pending.resolve(durableBatch('one','old'));await request})
  expect(result.current.batches).toEqual([])
  expect(changed).not.toHaveBeenCalled()
  expect(api.getUploadBatch).not.toHaveBeenCalled()
})

it('does not watch or refresh the new session after an old confirmation completes',async()=>{
  const pending=deferred<Awaited<ReturnType<typeof confirmUploadBatch>>>()
  vi.mocked(confirmUploadBatch).mockReturnValueOnce(pending.promise)
  const changed=vi.fn()
  const {result,rerender}=renderHook(({sessionId})=>useUploadBatches(sessionId,null,changed,[]),{initialProps:{sessionId:'old'}})
  const request=result.current.confirm('one',[])
  rerender({sessionId:'new'})
  await act(async()=>{pending.resolve({uploadBatchId:'one',status:'confirmed',modelStatus:'published',resourceStatus:'published',resources:[],diagnostics:[]});await request})
  expect(changed).not.toHaveBeenCalled()
  expect(getUploadBatch).not.toHaveBeenCalled()
})

it('does not publish an upload or continue uploading files after switching sessions',async()=>{
  const api=await import('../api/client')
  const pending=deferred<Awaited<ReturnType<typeof api.uploadScript>>>()
  vi.mocked(api.uploadScript).mockReturnValueOnce(pending.promise)
  const {result,rerender}=renderHook(({sessionId})=>useUploadBatches(sessionId,null,vi.fn(),[]),{initialProps:{sessionId:'old'}})
  let request!:Promise<void>
  act(()=>{request=result.current.upload([new File(['x'],'run.rss'),new File(['x'],'load.csv')])})
  rerender({sessionId:'new'})
  await act(async()=>{pending.resolve({} as Awaited<ReturnType<typeof api.uploadScript>>);await request})
  expect(result.current.queue).toEqual([])
  expect(uploadBatchFiles).not.toHaveBeenCalled()
})

it('keeps newer candidate choices while allowing independent batches to finish',async()=>{
  const api=await import('../api/client')
  const old=deferred<ReturnType<typeof durableBatch>>(), other=deferred<ReturnType<typeof durableBatch>>()
  vi.mocked(api.updateUploadCandidates).mockReturnValueOnce(old.promise).mockReturnValueOnce(other.promise).mockResolvedValueOnce({...durableBatch('one'),revision:3})
  const {result}=renderHook(()=>useUploadBatches('s',null,vi.fn(),[]))
  const first=result.current.updateCandidates('one',[]),independent=result.current.updateCandidates('two',[])
  await act(async()=>{await result.current.updateCandidates('one',[])})
  await act(async()=>{old.resolve({...durableBatch('one'),revision:2});other.resolve(durableBatch('two'));await Promise.all([first,independent])})
  expect(result.current.batches.find(value=>value.id==='one')?.revision).toBe(3)
  expect(result.current.batches.map(value=>value.id).sort()).toEqual(['one','two'])
})

it('does not let a newly observed durable id cancel an in-flight candidate update',async()=>{
  const api=await import('../api/client'),pending=deferred<ReturnType<typeof durableBatch>>()
  vi.mocked(api.updateUploadCandidates).mockReturnValueOnce(pending.promise)
  vi.mocked(getUploadBatch).mockResolvedValue({...durableBatch('one'),revision:2})
  const {result,rerender}=renderHook(({ids})=>useUploadBatches('s',null,vi.fn(),ids),{initialProps:{ids:[] as string[]}})
  const request=result.current.updateCandidates('one',[])
  rerender({ids:['one']})
  await act(async()=>{await Promise.resolve()})
  await act(async()=>{pending.resolve({...durableBatch('one'),revision:3});await request})
  expect(result.current.batches.find(value=>value.id==='one')?.revision).toBe(3)
})

it('recovers a server-confirmed batch by polling after a confirmation response is lost',async()=>{
  const ready={...durableBatch('one'),status:'ready_to_confirm' as const}
  vi.mocked(getUploadBatch).mockResolvedValueOnce(ready).mockResolvedValueOnce({...ready,status:'processing'}).mockResolvedValueOnce({...ready,status:'confirmed',revision:2})
  vi.mocked(confirmUploadBatch).mockRejectedValueOnce(new Error('response lost'))
  const changed=vi.fn()
  vi.useFakeTimers()
  try{
    const {result}=renderHook(()=>useUploadBatches('s',null,changed,[]))
    await act(async()=>result.current.watch('one'))
    expect(result.current.batches[0].status).toBe('ready_to_confirm')
    await act(async()=>{await expect(result.current.confirm('one',[])).rejects.toThrow('response lost')})
    await act(async()=>{await vi.advanceTimersByTimeAsync(500)})
    expect(result.current.batches[0].status).toBe('confirmed')
    expect(changed).toHaveBeenCalledTimes(1)
  }finally{vi.useRealTimers()}
})

it('does not restart polling when a confirmation fails after its session was replaced',async()=>{
  const pending=deferred<Awaited<ReturnType<typeof confirmUploadBatch>>>()
  vi.mocked(confirmUploadBatch).mockReturnValueOnce(pending.promise)
  const changed=vi.fn()
  const {result,rerender}=renderHook(({sessionId})=>useUploadBatches(sessionId,null,changed,[]),{initialProps:{sessionId:'old'}})
  const request=result.current.confirm('one',[])
  rerender({sessionId:'new'})
  await act(async()=>{pending.reject(new Error('response lost'));await request})
  expect(getUploadBatch).not.toHaveBeenCalled()
  expect(changed).not.toHaveBeenCalled()
  expect(result.current.batches).toEqual([])
})
