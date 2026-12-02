import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { downloadDataResource, getDataResource, getDataResourceRows } from '../../api/client'
import DataResourceWorkbench from './DataResourceWorkbench'

vi.mock('../../api/client',()=>({downloadDataResource:vi.fn(),getDataResource:vi.fn(),getDataResourceRows:vi.fn()}))

describe('DataResourceWorkbench',()=>{
  afterEach(()=>{vi.restoreAllMocks();vi.unstubAllGlobals()})
  beforeEach(()=>{
    vi.mocked(getDataResource).mockResolvedValue({id:'r',sessionId:'s',displayName:'负荷预测',alias:'forecast',status:'live',declaredSchemaRef:null,sourceKind:'upload',schema:[{name:'value',dtype:'Float64',nullable:false}],schemaHash:'schema',contentHash:'hash',rowCount:2,sizeBytes:20,originalAvailable:true,sourceBatchId:'b',sourceModelVersionId:null,replacedByResourceId:null,lineage:{},createdAtMs:1})
    vi.mocked(getDataResourceRows).mockResolvedValueOnce({resourceId:'r',columns:['value'],rows:[[1]],nextCursor:'next',diagnostics:{}}).mockResolvedValueOnce({resourceId:'r',columns:['value'],rows:[[2]],nextCursor:null,diagnostics:{}})
  })
  it('reads metadata and appends opaque cursor pages for the stable resource id',async()=>{
    render(<DataResourceWorkbench resourceId="r" onClose={vi.fn()}/>)
    expect(await screen.findByText('负荷预测')).toBeInTheDocument()
    expect(screen.getByText('1')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button',{name:'加载更多'}))
    await waitFor(()=>expect(getDataResourceRows).toHaveBeenLastCalledWith('r',{cursor:'next',limit:100},expect.any(AbortSignal)))
    expect(screen.getByText('2')).toBeInTheDocument()
  })

  it('shows strategy bundle metadata and never requests Parquet rows',async()=>{
    vi.mocked(getDataResource).mockResolvedValue({id:'b',sessionId:'s',displayName:'电压策略',alias:'voltage_cap',status:'live',declaredSchemaRef:'frames.strategy',resourceKind:'aoe_strategy_bundle',sourceKind:'upload',schema:{kind:'aoe_strategy_bundle',manifestSchema:'psa.aoe.strategy.bundle',schemaVersion:1,policyVersion:1,contentHash:'abc123',models:[{path:'models/01.csv',sha256:'def4567890abcdef',sizeBytes:42}]},schemaHash:'schema',contentHash:'zip-hash',rowCount:0,sizeBytes:80,originalAvailable:false,sourceBatchId:'batch',sourceModelVersionId:null,replacedByResourceId:null,lineage:{},createdAtMs:1})
    render(<DataResourceWorkbench resourceId="b" onClose={vi.fn()}/>)
    expect(await screen.findByText('AOE 策略包')).toBeInTheDocument()
    expect(screen.getByText(/psa\.aoe\.strategy\.bundle/)).toBeInTheDocument()
    expect(screen.getByText('models/01.csv')).toBeInTheDocument()
    expect(screen.getByRole('button',{name:'下载策略包'})).toBeInTheDocument()
    expect(getDataResourceRows).not.toHaveBeenCalled()
  })

  it('saves the strategy ZIP with its response filename and releases the object URL',async()=>{
    const resource=await getDataResource('b')
    vi.mocked(getDataResource).mockResolvedValue({...resource,id:'b',displayName:'电压策略',resourceKind:'aoe_strategy_bundle',schema:{models:[]}})
    const blob=new Blob(['strategy ZIP'],{type:'application/zip'})
    vi.mocked(downloadDataResource).mockResolvedValue({blob,filename:'voltage-strategy.zip'})
    const createObjectURL=vi.fn(()=> 'blob:strategy'),revokeObjectURL=vi.fn()
    vi.stubGlobal('URL',{...URL,createObjectURL,revokeObjectURL})
    const saved:Array<{href:string;filename:string}>=[]
    vi.spyOn(HTMLAnchorElement.prototype,'click').mockImplementation(function(this:HTMLAnchorElement){saved.push({href:this.href,filename:this.download})})
    render(<DataResourceWorkbench resourceId="b" onClose={vi.fn()}/>)
    fireEvent.click(await screen.findByRole('button',{name:'下载策略包'}))
    await waitFor(()=>expect(saved).toEqual([{href:'blob:strategy',filename:'voltage-strategy.zip'}]))
    expect(createObjectURL).toHaveBeenCalledWith(blob)
    expect(revokeObjectURL).toHaveBeenCalledWith('blob:strategy')
  })

  it('shows a strategy download failure in the workbench',async()=>{
    const resource=await getDataResource('b')
    vi.mocked(getDataResource).mockResolvedValue({...resource,id:'b',resourceKind:'aoe_strategy_bundle',schema:{models:[]}})
    vi.mocked(downloadDataResource).mockRejectedValue(new Error('策略包下载失败'))
    render(<DataResourceWorkbench resourceId="b" onClose={vi.fn()}/>)
    fireEvent.click(await screen.findByRole('button',{name:'下载策略包'}))
    expect(await screen.findByRole('alert')).toHaveTextContent('策略包下载失败')
  })
})
