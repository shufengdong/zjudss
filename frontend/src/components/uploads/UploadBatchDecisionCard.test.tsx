import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { expect, it, vi } from 'vitest'
import { uploadBatch } from '../../test/fixtures'
import type { UploadBatchActions } from '../../types'
import UploadBatchDecisionCard from './UploadBatchDecisionCard'

it('confirms a whole case switch with activation and history guidance', async () => {
  const batch = uploadBatch({ id:'5',clientBatchId:'case',sourceKind:'case',status:'ready_to_confirm',expiresAtMs:Date.now()+10000,
    candidates:[{id:'para',displayName:'para',proposedAlias:'para',purpose:'data_resource',selected:true,evidence:{}}] })
  const actions: UploadBatchActions = {updateParseSettings:vi.fn(),updateCandidates:vi.fn().mockResolvedValue({}),confirm:vi.fn().mockResolvedValue({}),discard:vi.fn(),addBatch:vi.fn(),watch:vi.fn()}
  const notify = vi.fn()
  render(<UploadBatchDecisionCard batch={batch} actions={actions} notify={notify} />)
  expect(screen.getByText(/历史模型版本、运行和结果保留/)).toBeInTheDocument()
  expect(screen.getByRole('combobox')).toBeDisabled()
  expect(screen.getByRole('textbox', {name:'para alias'})).toBeDisabled()
  fireEvent.click(screen.getByRole('button', {name:'确认切换案例'}))
  await waitFor(() => expect(actions.confirm).toHaveBeenCalledWith('5',expect.arrayContaining([expect.objectContaining({selected:true,purpose:'data_resource'})]),undefined))
  expect(notify).toHaveBeenCalledWith('案例已切换，模型版本已激活')
})

it('shows switch failures instead of claiming activation', async () => {
  const batch = uploadBatch({ id:'6',clientBatchId:'case',sourceKind:'case',status:'ready_to_confirm',diagnostics:{caseProjection:{title:'新案例'},caseSwitch:{previousCase:{batchId:4,title:'旧案例'},retiringResources:[{id:'r1',displayName:'参数',normalizedAlias:'para'}]}},expiresAtMs:Date.now()+10000 })
  const actions: UploadBatchActions = {updateParseSettings:vi.fn(),updateCandidates:vi.fn().mockResolvedValue({}),confirm:vi.fn().mockResolvedValue({status:'ready_to_confirm',diagnostics:[{message:'资源 para 与用户数据重名'}]}),discard:vi.fn(),addBatch:vi.fn(),watch:vi.fn()}
  const notify=vi.fn()
  render(<UploadBatchDecisionCard batch={batch} actions={actions} notify={notify} />)
  expect(screen.getByText('上一案例：旧案例')).toBeInTheDocument()
  expect(screen.getByText('将替换 1 个上一案例的配套数据资源。')).toBeInTheDocument()
  fireEvent.click(screen.getByRole('button',{name:'确认切换案例'}))
  await waitFor(() => expect(notify).toHaveBeenCalledWith('资源 para 与用户数据重名'))
  expect(notify).not.toHaveBeenCalledWith('案例已切换，模型版本已激活')
})

it('does not confirm or notify after leaving a batch while candidate updates are pending', async () => {
  let resolve!: (value: unknown) => void
  const updateCandidates = vi.fn().mockReturnValue(new Promise(done=>{resolve=done}))
  const confirm = vi.fn().mockResolvedValue({status:'confirmed'})
  const notify = vi.fn()
  const opened=render(<UploadBatchDecisionCard batch={uploadBatch()} actions={{updateCandidates,confirm,updateParseSettings:vi.fn(),discard:vi.fn(),addBatch:vi.fn(),watch:vi.fn()}} notify={notify} />)
  fireEvent.click(screen.getByRole('button',{name:'确认用途并发布'}))
  opened.unmount()
  await act(async()=>resolve({}))
  expect(confirm).not.toHaveBeenCalled()
  expect(notify).not.toHaveBeenCalled()
})

it('preserves edited decisions after a failed update and retries the same alias',async()=>{
  const batch=uploadBatch({candidates:[{id:'curve',displayName:'load.csv',proposedAlias:'original_load',purpose:'model_table',selected:true,evidence:{}}]})
  const actions:UploadBatchActions={updateCandidates:vi.fn().mockRejectedValueOnce(new Error('网络失败')).mockResolvedValueOnce({}),confirm:vi.fn().mockResolvedValue({status:'confirmed'}),updateParseSettings:vi.fn(),discard:vi.fn(),addBatch:vi.fn(),watch:vi.fn()}
  const notify=vi.fn()
  render(<UploadBatchDecisionCard batch={batch} actions={actions} notify={notify} />)
  fireEvent.change(screen.getByLabelText('load.csv用途'),{target:{value:'data_resource'}})
  fireEvent.change(screen.getByLabelText('load.csv alias'),{target:{value:'edited_load'}})
  fireEvent.click(screen.getByLabelText('选择 load.csv'))
  fireEvent.click(screen.getByRole('button',{name:'确认用途并发布'}))
  await waitFor(()=>expect(notify).toHaveBeenCalledWith('网络失败'))
  expect(screen.getByLabelText('load.csv alias')).toHaveValue('edited_load')
  expect(screen.getByLabelText('load.csv用途')).toHaveValue('data_resource')
  expect(screen.getByLabelText('选择 load.csv')).not.toBeChecked()
  fireEvent.click(screen.getByRole('button',{name:'确认用途并发布'}))
  await waitFor(()=>expect(actions.confirm).toHaveBeenCalledWith('12',[expect.objectContaining({candidateId:'curve',alias:'edited_load',purpose:'data_resource',selected:false})],undefined))
})

it('defers newer batch revisions until the pending action finishes',async()=>{
  let reject!:(cause:unknown)=>void
  const batch=uploadBatch({candidates:[{id:'curve',displayName:'load.csv',proposedAlias:'original_load',purpose:'data_resource',selected:true,evidence:{}}]})
  const actions:UploadBatchActions={updateCandidates:vi.fn().mockReturnValue(new Promise((_resolve,no)=>{reject=no})),confirm:vi.fn(),updateParseSettings:vi.fn(),discard:vi.fn(),addBatch:vi.fn(),watch:vi.fn()}
  const notify=vi.fn()
  const opened=render(<UploadBatchDecisionCard batch={batch} actions={actions} notify={notify} />)
  fireEvent.change(screen.getByLabelText('load.csv alias'),{target:{value:'edited_load'}})
  fireEvent.click(screen.getByRole('button',{name:'确认用途并发布'}))
  opened.rerender(<UploadBatchDecisionCard batch={{...batch,revision:batch.revision+1,candidates:[{...batch.candidates[0],proposedAlias:'server_load'}]}} actions={actions} notify={notify} />)
  expect(screen.getByLabelText('load.csv alias')).toHaveValue('edited_load')
  await act(async()=>reject(new Error('配置已变更')))
  expect(screen.getByLabelText('load.csv alias')).toHaveValue('server_load')
})
