import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, expect, it, vi } from 'vitest'
const view = vi.hoisted(() => ({
  id: 1, sessionId: 1, status: 'draft', revision: 1, templateCaseId: 'ieee34_one_microgrid',
  snapshotId: 'snap-1', intent: {}, createdAtMs: 1, updatedAtMs: 1, confirmedAtMs: null,
  config: {
    engineKind: 'psa_helics', templateCaseId: 'ieee34_one_microgrid', snapshotId: 'snap-1',
    federates: [
      { federateId: 'dn', role: 'distribution', modelVersionId: null, modelContentHash: null },
      { federateId: 'mg1', role: 'microgrid', modelVersionId: null, modelContentHash: null },
    ],
    dataBindings: [], structs: [], resultSelection: ['bus_voltage','pcc_exchange','coupling_status','summary'],
    pccs: [{ pccId: 'mg1', fromFederate: 'dn', toFederate: 'mg1', distributionBus: '824', microgridBus: 'pcc_mg1', zbR: 0.01, zbX: 0.03 }],
  },
}))

vi.mock('../../api/client', () => ({
  listCosimTemplates: vi.fn().mockResolvedValue([{ caseId: 'ieee34_one_microgrid', study: 'qsts', variant: 'one_mg', networks: ['dn','mg1'], microgrids: ['mg1'], tickCount: 61, stepS: 60, pccDefaults: [] }]),
  listVersions: vi.fn().mockResolvedValue([{ id: '7', workspaceId: '1', contentHash: 'a'.repeat(64), description: '版本 7', sourceSummary: {}, engineContractVersion: 'v', tables: [], createdAt: 'now' }]),
  listDataResources: vi.fn().mockResolvedValue({ resources: [], nextCursor: null }),
  createCosimStudy: vi.fn().mockResolvedValue(view),
  getCosimStudy: vi.fn().mockResolvedValue(view),
  getLatestCosimStudy: vi.fn().mockResolvedValue(null),
  listCosimStudies: vi.fn().mockResolvedValue({studies:[],nextOffset:null}),
  updateCosimStudy: vi.fn().mockImplementation((_id, revision, config) => Promise.resolve({ ...view, revision: revision + 1, config })),
  confirmCosimStudy: vi.fn().mockImplementation((_id, revision) => Promise.resolve({ ...view, status: 'confirmed', revision, config: view.config })),
  cancelCosimStudy: vi.fn().mockResolvedValue(undefined),
  listCosimRuns: vi.fn().mockResolvedValue([]),
  startCosimRun: vi.fn(),
  cancelCosimRun: vi.fn().mockResolvedValue(undefined),
  previewCosimRunDeletion: vi.fn(),
  deleteCosimRun: vi.fn().mockResolvedValue(undefined),
  cosimRunRows: vi.fn().mockResolvedValue({ columns: ['tick','v_mag_v'], rows: [[0,1.0]], offset: 0, nextOffset: null }),
  cosimRunDownloadUrl: (id: number, name: string) => `/api/cosim-runs/${id}/datasets/${name}/download`,
}))

import CosimStudyWorkbench from './CosimStudyWorkbench'

beforeEach(async () => {
  vi.clearAllMocks()
  const {getLatestCosimStudy,listCosimStudies,listCosimRuns,getCosimStudy,cosimRunRows} = await import('../../api/client')
  vi.mocked(getLatestCosimStudy).mockResolvedValue(null)
  vi.mocked(getCosimStudy).mockResolvedValue(view)
  vi.mocked(listCosimStudies).mockResolvedValue({studies:[],nextOffset:null})
  vi.mocked(listCosimRuns).mockResolvedValue([])
  vi.mocked(cosimRunRows).mockResolvedValue({columns:['tick','v_mag_v'],rows:[[0,1.0]],offset:0,nextOffset:null})
})

it('creates and saves a multi-network study with model versions', async () => {
  const notify = vi.fn()
  render(<CosimStudyWorkbench sessionId="1" onClose={vi.fn()} notify={notify} />)
  const template = await screen.findByLabelText('选择已发布 QSTS 模板')
  await waitFor(() => expect(template).toHaveValue('ieee34_one_microgrid'))
  fireEvent.click(screen.getByRole('button', { name: '创建研究配置' }))
  await screen.findByText('HELICS 联合仿真研究')
  expect(await screen.findByText('网络模型')).toBeInTheDocument()
  fireEvent.change(screen.getByLabelText('dn模型版本'), { target: { value: '7' } })
  fireEvent.change(screen.getByLabelText('mg1模型版本'), { target: { value: '7' } })
  fireEvent.click(screen.getByRole('button', { name: '保存' }))
  const { updateCosimStudy } = await import('../../api/client')
  await waitFor(() => expect(updateCosimStudy).toHaveBeenCalled())
  const call = vi.mocked(updateCosimStudy).mock.calls[0]
  expect(call[1]).toBe(1)
  expect(call[2].federates.every((federate) => federate.modelVersionId === 7)).toBe(true)
})

it('edits a PCC and confirms after saving', async () => {
  render(<CosimStudyWorkbench sessionId="1" studyId={1} onClose={vi.fn()} notify={vi.fn()} />)
  const bus = await screen.findByLabelText('mg1配网母线')
  fireEvent.change(bus, { target: { value: '834' } })
  fireEvent.click(screen.getByRole('button', { name: '确认冻结' }))
  const { updateCosimStudy, confirmCosimStudy } = await import('../../api/client')
  await waitFor(() => expect(confirmCosimStudy).toHaveBeenCalled())
  const updateCalls = vi.mocked(updateCosimStudy).mock.calls
  expect(updateCalls[updateCalls.length - 1][2].pccs[0].distributionBus).toBe('834')
  const confirmCalls = vi.mocked(confirmCosimStudy).mock.calls
  expect(confirmCalls[confirmCalls.length - 1][1]).toBe(2)
})

it('restores the saved study after closing reopening and refreshing', async () => {
  const api = await import('../../api/client')
  const opened = render(<CosimStudyWorkbench sessionId="1" onClose={vi.fn()} notify={vi.fn()} />)
  await screen.findByRole('button', {name:'创建研究配置'})
  await waitFor(() => expect(screen.getByLabelText('选择已发布 QSTS 模板')).toHaveValue('ieee34_one_microgrid'))
  fireEvent.click(screen.getByRole('button', {name:'创建研究配置'}))
  fireEvent.change(await screen.findByLabelText('mg1配网母线'), {target:{value:'834'}})
  fireEvent.click(screen.getByRole('button', {name:'保存'}))
  await waitFor(() => expect(screen.getByText('draft · r2')).toBeInTheDocument())
  const saved = {...view, revision:2, config:{...view.config,pccs:[{...view.config.pccs[0],distributionBus:'834'}]}}
  vi.mocked(api.getLatestCosimStudy).mockResolvedValue(saved)
  opened.unmount()
  const reopened = render(<CosimStudyWorkbench sessionId="1" onClose={vi.fn()} notify={vi.fn()} />)
  expect(await screen.findByLabelText('mg1配网母线')).toHaveValue('834')
  expect(screen.getByText('draft · r2')).toBeInTheDocument()
  reopened.unmount()
  render(<CosimStudyWorkbench sessionId="1" onClose={vi.fn()} notify={vi.fn()} />)
  expect(await screen.findByLabelText('mg1配网母线')).toHaveValue('834')
  expect(api.createCosimStudy).toHaveBeenCalledTimes(1)
})

it('restores a frozen configuration as read only without claiming execution', async () => {
  const {getLatestCosimStudy} = await import('../../api/client')
  vi.mocked(getLatestCosimStudy).mockResolvedValue({...view,status:'confirmed'})
  render(<CosimStudyWorkbench sessionId="1" onClose={vi.fn()} notify={vi.fn()} />)
  expect(await screen.findByLabelText('mg1配网母线')).toBeDisabled()
  expect(screen.getByRole('button',{name:'保存'})).toBeDisabled()
  expect(screen.getByText('运行与结果')).toBeInTheDocument()
  expect(screen.getByRole('button', { name: '启动联合仿真' })).toBeInTheDocument()
  expect(screen.queryByText('branch_current')).not.toBeInTheDocument()
  expect(screen.queryByText('device_state')).not.toBeInTheDocument()
})

it('shows confirmed study runs and previews result rows', async () => {
  const confirmed = { ...view, status: 'confirmed', confirmedAtMs: 2 }
  const { getCosimStudy, listCosimRuns, cosimRunRows } = await import('../../api/client')
  vi.mocked(getCosimStudy).mockResolvedValueOnce(confirmed)
  vi.mocked(listCosimRuns).mockResolvedValue([{
    id: 9, sessionId: 1, studyId: 1, studyRevision: 1, clientRunId: 'run-1', status: 'succeeded', stage: 'succeeded',
    helicsSnapshotId: 'snap-1', configSha256: 'a'.repeat(64), createdAtMs: 1, startedAtMs: 1, finishedAtMs: 2, error: null,
    datasets: [{ name: 'bus_voltage', fileName: 'bus_voltage.parquet', schema: [], schemaHash: 'b'.repeat(64), rowCount: 1, sizeBytes: 100, sha256: 'c'.repeat(64) }],
  }])
  render(<CosimStudyWorkbench sessionId="1" studyId={1} onClose={vi.fn()} notify={vi.fn()} />)
  fireEvent.click(await screen.findByRole('button', { name: '查看' }))
  await waitFor(() => expect(cosimRunRows).toHaveBeenCalledWith(9, 'bus_voltage', 0, 20))
  expect(await screen.findByText('v_mag_v')).toBeInTheDocument()
})


it('previews and confirms deletion of a terminal run', async () => {
  const confirmed = { ...view, status: 'confirmed', confirmedAtMs: 2 }
  const api = await import('../../api/client')
  const run = {
    id: 9, sessionId: 1, studyId: 1, studyRevision: 1, clientRunId: 'run-1', status: 'succeeded', stage: 'succeeded',
    helicsSnapshotId: 'snap-1', configSha256: 'a'.repeat(64), createdAtMs: 1, startedAtMs: 1, finishedAtMs: 2, error: null,
    datasets: [{ name: 'bus_voltage', fileName: 'bus_voltage.parquet', schema: [], schemaHash: 'b'.repeat(64), rowCount: 1, sizeBytes: 100, sha256: 'c'.repeat(64) }],
  }
  let deleted = false
  vi.mocked(api.getCosimStudy).mockResolvedValue(confirmed)
  vi.mocked(api.listCosimRuns).mockImplementation(async () => deleted ? [] : [run])
  vi.mocked(api.previewCosimRunDeletion).mockResolvedValue({
    impactToken: 'token', expiresAt: 'soon',
    impact: { status: 'succeeded', resultCount: 1, resultBytes: 100, inputArtifactCount: 2, derivedReferenceCount: 0, promotedReferenceCount: 0, resultIds: [11] },
  })
  vi.mocked(api.deleteCosimRun).mockImplementation(async () => { deleted = true })
  render(<CosimStudyWorkbench sessionId="1" studyId={1} onClose={vi.fn()} notify={vi.fn()} />)
  fireEvent.click(await screen.findByRole('button', { name: '删除运行' }))
  expect(await screen.findByText(/1 个结果数据集（100 B）/)).toBeInTheDocument()
  expect(screen.getByText(/2 个冻结输入 artifact/)).toBeInTheDocument()
  fireEvent.click(screen.getByRole('button', { name: '确认删除' }))
  await waitFor(() => expect(api.deleteCosimRun).toHaveBeenCalledWith(9, 'token'))
  await waitFor(() => expect(screen.queryByRole('button', { name: '删除运行' })).not.toBeInTheDocument())
})

it('selects an older confirmed study after reopening a newer draft', async () => {
  const api = await import('../../api/client')
  vi.mocked(api.getLatestCosimStudy).mockResolvedValue({...view,id:2})
  vi.mocked(api.listCosimStudies).mockResolvedValue({studies:[{...view,id:2},{...view,status:'confirmed'}],nextOffset:null})
  vi.mocked(api.getCosimStudy).mockResolvedValue({...view,status:'confirmed'})
  render(<CosimStudyWorkbench sessionId="1" onClose={vi.fn()} notify={vi.fn()} />)
  fireEvent.change(await screen.findByLabelText('研究历史'),{target:{value:'1'}})
  expect(await screen.findByRole('button',{name:'启动联合仿真'})).toBeInTheDocument()
  expect(api.getCosimStudy).toHaveBeenCalledWith(1)
})

it('uses server nextOffset for result pagination and returns to the previous page', async () => {
  const api = await import('../../api/client')
  vi.mocked(api.getCosimStudy).mockResolvedValue({...view,status:'confirmed'})
  vi.mocked(api.listCosimRuns).mockResolvedValue([{
    id: 9, sessionId: 1, studyId: 1, studyRevision: 1, clientRunId: 'run-1', status: 'succeeded', stage: 'succeeded',
    helicsSnapshotId: 'snap-1', configSha256: 'a'.repeat(64), createdAtMs: 1, startedAtMs: 1, finishedAtMs: 2, error: null,
    datasets: [{ name: 'bus_voltage', fileName: 'bus_voltage.parquet', schema: [], schemaHash: 'b'.repeat(64), rowCount: 1, sizeBytes: 100, sha256: 'c'.repeat(64) }],
  }])
  vi.mocked(api.cosimRunRows).mockImplementation(async (_run,_name,offset=0)=>({columns:['tick'],rows:[[offset]],offset,nextOffset:offset===0?37:null}))
  render(<CosimStudyWorkbench sessionId="1" studyId={1} onClose={vi.fn()} notify={vi.fn()} />)
  fireEvent.click(await screen.findByRole('button',{name:'查看'}))
  fireEvent.click(await screen.findByRole('button',{name:'下一页'}))
  await waitFor(()=>expect(api.cosimRunRows).toHaveBeenLastCalledWith(9,'bus_voltage',37,20))
  fireEvent.click(screen.getByRole('button',{name:'上一页'}))
  await waitFor(()=>expect(api.cosimRunRows).toHaveBeenLastCalledWith(9,'bus_voltage',0,20))
})

const deferred = <T,>() => {
  let resolve!: (value: T) => void
  let reject!: (cause: unknown) => void
  const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no })
  return { promise, resolve, reject }
}

it('keeps the newest history selection when earlier study responses arrive last', async () => {
  const api = await import('../../api/client')
  const old = deferred<typeof view>()
  vi.mocked(api.getLatestCosimStudy).mockResolvedValue(view)
  vi.mocked(api.listCosimStudies).mockResolvedValue({studies:[view,{...view,id:2},{...view,id:3}],nextOffset:null})
  vi.mocked(api.getCosimStudy).mockImplementation(id => id === 2 ? old.promise : Promise.resolve({...view,id:3,revision:3}))
  render(<CosimStudyWorkbench sessionId="1" onClose={vi.fn()} notify={vi.fn()} />)
  await screen.findByText('draft · r1')
  fireEvent.change(screen.getByLabelText('研究历史'),{target:{value:'2'}})
  expect(screen.getByLabelText('研究历史')).toBeEnabled()
  fireEvent.change(screen.getByLabelText('研究历史'),{target:{value:'3'}})
  await screen.findByText('draft · r3')
  await act(async()=>old.resolve({...view,id:2,revision:2}))
  expect(screen.getByLabelText('研究历史')).toHaveValue('3')
  expect(screen.getByText('draft · r3')).toBeInTheDocument()
})

it('ignores a save from an old session including notifications and busy cleanup', async () => {
  const api = await import('../../api/client')
  const save = deferred<typeof view>(), load = deferred<typeof view>()
  const notify = vi.fn()
  vi.mocked(api.getCosimStudy).mockResolvedValueOnce(view).mockReturnValueOnce(load.promise)
  vi.mocked(api.updateCosimStudy).mockReturnValueOnce(save.promise)
  const opened = render(<CosimStudyWorkbench sessionId="1" studyId={1} onClose={vi.fn()} notify={notify} />)
  fireEvent.click(await screen.findByRole('button',{name:'保存'}))
  opened.rerender(<CosimStudyWorkbench sessionId="2" studyId={2} onClose={vi.fn()} notify={notify} />)
  await act(async()=>save.resolve({...view,revision:8}))
  expect(screen.queryByText('draft · r8')).not.toBeInTheDocument()
  expect(screen.getByRole('button',{name:'创建研究配置'})).toBeDisabled()
  expect(notify).not.toHaveBeenCalled()
  await act(async()=>load.resolve({...view,id:2,sessionId:2}))
  expect(screen.getByLabelText('研究历史')).toHaveValue('2')
})

it('does not reopen a closed preview when an older page finishes', async () => {
  const api = await import('../../api/client')
  const page = deferred<{columns:string[];rows:unknown[][];offset:number;nextOffset:number|null}>()
  vi.mocked(api.getCosimStudy).mockResolvedValue({...view,status:'confirmed'})
  vi.mocked(api.listCosimRuns).mockResolvedValue([{
    id:9,sessionId:1,studyId:1,studyRevision:1,clientRunId:'run-1',status:'succeeded',stage:'succeeded',
    helicsSnapshotId:'snap-1',configSha256:'a'.repeat(64),createdAtMs:1,startedAtMs:1,finishedAtMs:2,error:null,
    datasets:[{name:'bus_voltage',fileName:'bus_voltage.parquet',schema:[],schemaHash:'b'.repeat(64),rowCount:30,sizeBytes:100,sha256:'c'.repeat(64)}],
  }])
  vi.mocked(api.cosimRunRows).mockResolvedValueOnce({columns:['tick'],rows:[[0]],offset:0,nextOffset:20}).mockReturnValueOnce(page.promise)
  render(<CosimStudyWorkbench sessionId="1" studyId={1} onClose={vi.fn()} notify={vi.fn()} />)
  fireEvent.click(await screen.findByRole('button',{name:'查看'}))
  fireEvent.click(await screen.findByRole('button',{name:'下一页'}))
  fireEvent.click(screen.getByRole('button',{name:'关闭预览'}))
  await act(async()=>page.resolve({columns:['tick'],rows:[[20]],offset:20,nextOffset:null}))
  expect(screen.queryByRole('button',{name:'关闭预览'})).not.toBeInTheDocument()
})

const finishedRun = {
  id:9,sessionId:1,studyId:1,studyRevision:1,clientRunId:'run-1',status:'succeeded',stage:'succeeded',
  helicsSnapshotId:'snap-1',configSha256:'a'.repeat(64),createdAtMs:1,startedAtMs:1,finishedAtMs:2,error:null,datasets:[],
}

it('keeps slow run polling requests alive until their results can be displayed',async()=>{
  const api=await import('../../api/client'),pending=deferred<typeof finishedRun[]>()
  vi.mocked(api.getCosimStudy).mockResolvedValue({...view,status:'confirmed'})
  vi.mocked(api.listCosimRuns).mockReturnValueOnce(pending.promise).mockReturnValue(new Promise(()=>{}))
  vi.useFakeTimers()
  try{
    render(<CosimStudyWorkbench sessionId="1" studyId={1} onClose={vi.fn()} notify={vi.fn()} />)
    await act(async()=>{await Promise.resolve()})
    await act(async()=>{await vi.advanceTimersByTimeAsync(1600)})
    await act(async()=>pending.resolve([finishedRun]))
    expect(screen.getByLabelText('运行 9')).toBeInTheDocument()
  }finally{vi.useRealTimers()}
})

it('does not restore a deleted run from an earlier polling response',async()=>{
  const api=await import('../../api/client'),pending=deferred<typeof finishedRun[]>()
  vi.mocked(api.getCosimStudy).mockResolvedValue({...view,status:'confirmed'})
  vi.mocked(api.listCosimRuns).mockResolvedValueOnce([finishedRun]).mockReturnValueOnce(pending.promise)
  vi.mocked(api.previewCosimRunDeletion).mockResolvedValue({impactToken:'token',expiresAt:'soon',impact:{status:'succeeded',resultCount:0,resultBytes:0,inputArtifactCount:0,derivedReferenceCount:0,promotedReferenceCount:0,resultIds:[]}})
  vi.mocked(api.deleteCosimRun).mockResolvedValue()
  vi.useFakeTimers()
  try{
    render(<CosimStudyWorkbench sessionId="1" studyId={1} onClose={vi.fn()} notify={vi.fn()} />)
    await act(async()=>{await Promise.resolve()})
    await act(async()=>{await vi.advanceTimersByTimeAsync(1600)})
    await act(async()=>fireEvent.click(screen.getByRole('button',{name:'删除运行'})))
    await act(async()=>fireEvent.click(screen.getByRole('button',{name:'确认删除'})))
    expect(screen.queryByLabelText('运行 9')).not.toBeInTheDocument()
    await act(async()=>pending.resolve([finishedRun]))
    expect(screen.queryByLabelText('运行 9')).not.toBeInTheDocument()
  }finally{vi.useRealTimers()}
})

it('stops the previous run panel from notifying as soon as another study is selected',async()=>{
  const api=await import('../../api/client'),pending=deferred<typeof finishedRun>(),next=deferred<typeof view>()
  const notify=vi.fn()
  vi.mocked(api.getCosimStudy).mockResolvedValueOnce({...view,status:'confirmed'}).mockReturnValueOnce(next.promise)
  vi.mocked(api.listCosimStudies).mockResolvedValue({studies:[view,{...view,id:2}],nextOffset:null})
  vi.mocked(api.startCosimRun).mockReturnValueOnce(pending.promise)
  render(<CosimStudyWorkbench sessionId="1" studyId={1} onClose={vi.fn()} notify={notify} />)
  fireEvent.click(await screen.findByRole('button',{name:'启动联合仿真'}))
  fireEvent.change(screen.getByLabelText('研究历史'),{target:{value:'2'}})
  await act(async()=>pending.resolve(finishedRun))
  expect(notify).not.toHaveBeenCalled()
  await act(async()=>next.resolve({...view,id:2}))
})
