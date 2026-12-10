import {useEffect, useMemo, useRef, useState} from 'react'
import type {CosimDatasetPage, CosimRunDeletionPreview, CosimRunView, CosimStudyConfig, CosimStudyView, CosimTemplate, DataResourceView, ModelVersion} from '../../types'
import {COSIM_RESULTS} from '../../types'
import {cancelCosimRun,cancelCosimStudy,confirmCosimStudy,cosimRunDownloadUrl,cosimRunRows,createCosimStudy,deleteCosimRun,getCosimStudy,getLatestCosimStudy,listCosimRuns,listCosimStudies,listCosimTemplates,listDataResources,listVersions,previewCosimRunDeletion,startCosimRun,updateCosimStudy} from '../../api/client'

import {useRequestGate} from '../../hooks/useRequestGate'

const DATA_INPUTS = [
  {name:'scenario.distribution_load_multiplier',label:'配网负荷倍率'},
  {name:'scenario.microgrid_load_multiplier',label:'微电网负荷倍率'},
  {name:'scenario.events',label:'离散事件'},
]

export default function CosimStudyWorkbench({sessionId,studyId,onClose,notify,onOpenDataset}:{sessionId:string;studyId?:number;onClose:()=>void;notify:(text:string)=>void;onOpenDataset?:(datasetId:string)=>void}){
  const {begin,isCurrent,invalidate}=useRequestGate()
  const {begin:beginHistory,isCurrent:isHistoryCurrent,invalidate:invalidateHistory}=useRequestGate()
  const close=()=>{invalidate();invalidateHistory();onClose()}
  const[templates,setTemplates]=useState<CosimTemplate[]>([]),[versions,setVersions]=useState<ModelVersion[]>([]),[resources,setResources]=useState<DataResourceView[]>([])
  const[template,setTemplate]=useState(''),[study,setStudy]=useState<CosimStudyView|null>(null),[config,setConfig]=useState<CosimStudyConfig|null>(null)
  const[history,setHistory]=useState<CosimStudyView[]>([]),[historyNext,setHistoryNext]=useState<number|null>(null)
  const[busy,setBusy]=useState(false),[error,setError]=useState<string|null>(null)
  useEffect(()=>{let live=true;void Promise.all([listCosimTemplates(),listVersions(sessionId),listDataResources(sessionId,{limit:100})]).then(([tpl,ver,page])=>{if(!live)return
    setTemplates(tpl);setVersions(ver);setResources(page.resources);setTemplate(current=>current||tpl[0]?.caseId||'')
  }).catch(cause=>{if(live)setError(cause instanceof Error?cause.message:'加载 HELICS 模板失败')});return()=>{live=false}},[sessionId])
  useEffect(()=>{const ticket=begin();setStudy(null);setConfig(null);setError(null);setBusy(true)
    void (studyId===undefined?getLatestCosimStudy(sessionId):getCosimStudy(studyId)).then(value=>{if(isCurrent(ticket)&&value){setStudy(value);setConfig(value.config);setTemplate(value.templateCaseId)}}).catch(cause=>{if(isCurrent(ticket))setError(cause instanceof Error?cause.message:'读取研究配置失败')}).finally(()=>{if(isCurrent(ticket))setBusy(false)});return invalidate},[sessionId,studyId,begin,isCurrent,invalidate])
  useEffect(()=>{const ticket=beginHistory();setHistory([]);setHistoryNext(null);void listCosimStudies(sessionId).then(page=>{if(isHistoryCurrent(ticket)){setHistory(page.studies);setHistoryNext(page.nextOffset)}}).catch(cause=>{if(isHistoryCurrent(ticket))setError(cause instanceof Error?cause.message:'读取研究历史失败')});return invalidateHistory},[sessionId,beginHistory,isHistoryCurrent,invalidateHistory])
  useEffect(()=>{if(study)setHistory(values=>[study,...values.filter(value=>value.id!==study.id)])},[study])
  const selectStudy=async(id:string)=>{if(!id)return;const ticket=begin();setStudy(null);setConfig(null);setBusy(true);setError(null);try{const value=await getCosimStudy(Number(id));if(!isCurrent(ticket))return;setStudy(value);setConfig(value.config);setTemplate(value.templateCaseId)}catch(cause){if(isCurrent(ticket))setError(cause instanceof Error?cause.message:'读取研究配置失败')}finally{if(isCurrent(ticket))setBusy(false)}}
  const moreHistory=async()=>{if(historyNext===null)return;const ticket=beginHistory();try{const page=await listCosimStudies(sessionId,historyNext);if(!isHistoryCurrent(ticket))return;setHistory(values=>[...values,...page.studies.filter(study=>!values.some(value=>value.id===study.id))]);setHistoryNext(page.nextOffset)}catch(cause){if(isHistoryCurrent(ticket))setError(cause instanceof Error?cause.message:'读取研究历史失败')}}
  const mutable=study!==null&&['draft','ready_to_confirm'].includes(study.status)
  const activeVersions=useMemo(()=>versions,[versions])
  const create=async()=>{if(!template)return;const ticket=begin();setBusy(true);setError(null);try{const value=await createCosimStudy(sessionId,template,{text:`使用模板 ${template} 创建联合仿真`});if(!isCurrent(ticket))return;setStudy(value);setConfig(value.config);notify('联合仿真研究已创建')}catch(cause){if(isCurrent(ticket))setError(cause instanceof Error?cause.message:'创建失败')}finally{if(isCurrent(ticket))setBusy(false)}}
  // 确认与保存共用同一代次，切换研究后不再继续冻结旧研究。
  const persist=async(freeze=false):Promise<CosimStudyView|null>=>{if(!study||!config)return null;const ticket=begin();setBusy(true);setError(null);try{let value=await updateCosimStudy(study.id,study.revision,config);if(!isCurrent(ticket))return null;setStudy(value);setConfig(value.config);notify('研究配置已保存');if(freeze){value=await confirmCosimStudy(value.id,value.revision);if(!isCurrent(ticket))return null;setStudy(value);setConfig(value.config);notify('研究配置已冻结')}return value}catch(cause){if(isCurrent(ticket))setError(cause instanceof Error?cause.message:freeze?'确认失败':'保存失败');return null}finally{if(isCurrent(ticket))setBusy(false)}}
  // 先保存当前编辑值，再用返回的 revision 冻结；冻结与 RunPanel 的启动是两个独立动作。
  const confirm=()=>persist(true)
  const cancel=async()=>{if(!study)return;const ticket=begin();setBusy(true);setError(null);try{await cancelCosimStudy(study.id,study.revision);if(!isCurrent(ticket))return;notify('研究配置已取消');close()}catch(cause){if(isCurrent(ticket))setError(cause instanceof Error?cause.message:'取消失败')}finally{if(isCurrent(ticket))setBusy(false)}}
  const updateFederate=(index:number,versionId:string)=>{if(!config)return;const version=activeVersions.find(value=>value.id===versionId);setConfig({...config,federates:config.federates.map((federate,position)=>position===index?{...federate,modelVersionId:version?Number(version.id):null,modelContentHash:version?.contentHash??null}:federate)})}
  const updateBinding=(name:string,resourceId:string)=>{if(!config)return;const resource=resources.find(value=>value.id===resourceId);const rest=config.dataBindings.filter(binding=>binding.inputName!==name);setConfig({...config,dataBindings:resource?[...rest,{inputName:name,resourceId:resource.id,contentHash:resource.contentHash}]:rest})}
  const updatePcc=(index:number,patch:Partial<CosimStudyConfig['pccs'][number]>)=>{if(!config)return;setConfig({...config,pccs:config.pccs.map((pcc,position)=>position===index?{...pcc,...patch}:pcc)})}
  const toggleResult=(name:string,checked:boolean)=>{if(!config)return;setConfig({...config,resultSelection:checked?Array.from(new Set([...config.resultSelection,name])):config.resultSelection.filter(value=>value!==name)})}
  return <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/30 p-0 sm:p-6" role="dialog" aria-label="联合仿真研究">
    <div className="flex h-full w-full max-w-5xl flex-col overflow-hidden bg-white shadow-2xl sm:h-auto sm:max-h-full sm:rounded-xl">
      <header className="flex items-center gap-2 border-b px-4 py-3">
        <h2 className="text-sm font-semibold">HELICS 联合仿真研究</h2>
        {study&&<span className="rounded bg-slate-100 px-2 py-0.5 text-xs">{study.status} · r{study.revision}</span>}
        {study&&<button type="button" disabled={busy} onClick={()=>{invalidate();setStudy(null);setConfig(null);setError(null);setBusy(false)}} className="rounded border px-2 py-1 text-xs">新建研究配置</button>}
        <button type="button" onClick={close} aria-label="关闭联合仿真" className="ml-auto rounded border px-2 py-1 text-xs">关闭</button>
      </header>
      <div className="flex-1 space-y-4 overflow-y-auto p-4 text-xs">
        <div className="flex items-center gap-2"><label htmlFor="cosim-history">研究历史</label><select id="cosim-history" value={study?.id??''} onChange={event=>void selectStudy(event.target.value)} className="rounded border px-2 py-1"><option value="">选择已保存研究</option>{history.map(value=><option key={value.id} value={value.id}>研究 #{value.id} · {value.status} · r{value.revision}</option>)}</select>{historyNext!==null&&<button type="button" onClick={()=>void moreHistory()}>更多研究</button>}</div>
        {error&&<div role="alert" className="rounded border border-red-200 bg-red-50 p-2 text-red-700">{error}</div>}
        {!study?<section className="space-y-3">
          <label className="block font-semibold" htmlFor="cosim-template">选择已发布 QSTS 模板</label>
          <select id="cosim-template" value={template} onChange={event=>setTemplate(event.target.value)} className="w-full rounded border px-2 py-1.5">
            {templates.map(value=><option key={value.caseId} value={value.caseId}>{value.caseId} · {value.networks.join('/')} · {value.tickCount??'?'} tick</option>)}
          </select>
          <button type="button" disabled={busy||!template} onClick={()=>void create()} className="rounded bg-brand-500 px-3 py-1.5 text-white disabled:opacity-40">创建研究配置</button>
        </section>:config&&<><fieldset disabled={busy||!mutable} className="space-y-4">
          <section>
            <h3 className="font-semibold">网络模型</h3>
            <div className="mt-2 space-y-2">
              {config.federates.map((federate,index)=><label key={federate.federateId} className="grid gap-2 sm:grid-cols-[8rem_minmax(0,1fr)] sm:items-center">
                <span>{federate.federateId} · {federate.role}</span>
                <select aria-label={`${federate.federateId}模型版本`} value={federate.modelVersionId??''} onChange={event=>updateFederate(index,event.target.value)} className="rounded border px-2 py-1.5">
                  <option value="">请选择模型版本</option>
                  {activeVersions.map(version=><option key={version.id} value={version.id}>{version.description||`版本 ${version.id}`} · {version.contentHash.slice(0,8)}</option>)}
                </select>
              </label>)}
            </div>
          </section>
          <section>
            <h3 className="font-semibold">Data 输入</h3>
            {DATA_INPUTS.map(input=><label key={input.name} className="mt-2 grid gap-2 sm:grid-cols-[12rem_minmax(0,1fr)] sm:items-center">
              <span>{input.label}</span>
              <select aria-label={input.label} value={config.dataBindings.find(binding=>binding.inputName===input.name)?.resourceId??''} onChange={event=>updateBinding(input.name,event.target.value)} className="rounded border px-2 py-1.5">
                <option value="">使用模板默认值</option>
                {resources.map(resource=><option key={resource.id} value={resource.id}>{resource.displayName} · {resource.alias}</option>)}
              </select>
            </label>)}
          </section>
          <section>
            <h3 className="font-semibold">PCC 连接</h3>
            <div className="mt-2 overflow-x-auto">
              <table className="min-w-full border-collapse text-left"><thead><tr><th className="border-b p-1">PCC</th><th className="border-b p-1">配网母线</th><th className="border-b p-1">微电网母线</th><th className="border-b p-1">Zb R</th><th className="border-b p-1">Zb X</th></tr></thead><tbody>
                {config.pccs.map((pcc,index)=><tr key={pcc.pccId}>
                  <td className="border-b p-1">{pcc.pccId}</td>
                  <td className="border-b p-1"><input aria-label={`${pcc.pccId}配网母线`} value={pcc.distributionBus} onChange={event=>updatePcc(index,{distributionBus:event.target.value})} className="w-28 rounded border px-1 py-0.5"/></td>
                  <td className="border-b p-1"><input aria-label={`${pcc.pccId}微电网母线`} value={pcc.microgridBus} onChange={event=>updatePcc(index,{microgridBus:event.target.value})} className="w-28 rounded border px-1 py-0.5"/></td>
                  <td className="border-b p-1"><input aria-label={`${pcc.pccId}ZbR`} type="number" step="0.001" value={pcc.zbR} onChange={event=>updatePcc(index,{zbR:Number(event.target.value)})} className="w-24 rounded border px-1 py-0.5"/></td>
                  <td className="border-b p-1"><input aria-label={`${pcc.pccId}ZbX`} type="number" step="0.001" value={pcc.zbX} onChange={event=>updatePcc(index,{zbX:Number(event.target.value)})} className="w-24 rounded border px-1 py-0.5"/></td>
                </tr>)}
              </tbody></table>
            </div>
          </section>
          <section>
            <h3 className="font-semibold">结果选择</h3>
            <div className="mt-2 grid grid-cols-2 gap-1 sm:grid-cols-3">{COSIM_RESULTS.map(name=><label key={name} className="flex items-center gap-2"><input type="checkbox" checked={config.resultSelection.includes(name)} onChange={event=>toggleResult(name,event.target.checked)}/>{name}</label>)}</div>
          </section>
          {study.validationErrors?.length?<div role="alert" className="rounded border border-amber-200 bg-amber-50 p-2 text-amber-800">{study.validationErrors.join('；')}</div>:null}
          <div className="flex flex-wrap gap-2 border-t pt-3">
            <button type="button" disabled={busy||!mutable} onClick={()=>void persist()} className="rounded bg-brand-500 px-3 py-1.5 text-white disabled:opacity-40">保存</button>
            <button type="button" disabled={busy||!mutable} onClick={()=>void confirm()} className="rounded bg-emerald-600 px-3 py-1.5 text-white disabled:opacity-40">确认冻结</button>
            <button type="button" disabled={busy||!mutable} onClick={()=>void cancel()} className="rounded border px-3 py-1.5 disabled:opacity-40">取消研究</button>
          </div>
        </fieldset>
        {study.status==='confirmed'&&<RunPanel key={`${sessionId}:${study.id}`} study={study} notify={notify} onOpenDataset={onOpenDataset}/>}
        </>}
      </div>
    </div>
  </div>
}

function RunPanel({study,notify,onOpenDataset}:{study:CosimStudyView;notify:(text:string)=>void;onOpenDataset?:(datasetId:string)=>void}){
  const {begin,isCurrent}=useRequestGate()
  const {begin:beginPreview,isCurrent:isPreviewCurrent,invalidate:invalidatePreview}=useRequestGate()
  const {begin:beginList,isCurrent:isListCurrent,invalidate:invalidateList}=useRequestGate()
  const listPending=useRef<ReturnType<typeof beginList>|null>(null)
  const[runs,setRuns]=useState<CosimRunView[]>([]),[busy,setBusy]=useState(false),[error,setError]=useState<string|null>(null)
  const[pageOffsets,setPageOffsets]=useState<number[]>([])
  const[preview,setPreview]=useState<{runId:number;dataset:string;page:CosimDatasetPage}|null>(null)
  const[deletion,setDeletion]=useState<{runId:number;preview:CosimRunDeletionPreview}|null>(null)
  const refresh=async(force=false)=>{if(!force&&listPending.current&&isListCurrent(listPending.current))return;const ticket=beginList();listPending.current=ticket;try{const value=await listCosimRuns(study.id);if(isListCurrent(ticket))setRuns(value)}catch(cause){if(isListCurrent(ticket))setError(cause instanceof Error?cause.message:'读取运行失败')}finally{if(listPending.current===ticket)listPending.current=null}}
  useEffect(()=>{void refresh();const timer=window.setInterval(()=>void refresh(),1500);return()=>window.clearInterval(timer)},[study.id])
  const start=async()=>{const ticket=begin();setBusy(true);setError(null);try{const run=await startCosimRun(study.id,crypto.randomUUID?.()??`${Date.now()}-${Math.random()}`);if(!isCurrent(ticket))return;invalidateList();setRuns(value=>[run,...value.filter(item=>item.id!==run.id)]);notify('联合仿真已提交')}catch(cause){if(isCurrent(ticket))setError(cause instanceof Error?cause.message:'启动失败')}finally{if(isCurrent(ticket))setBusy(false)}}
  const cancel=async(id:number)=>{const ticket=begin();setBusy(true);setError(null);try{await cancelCosimRun(id);if(!isCurrent(ticket))return;await refresh(true);if(isCurrent(ticket))notify('已请求取消联合仿真')}catch(cause){if(isCurrent(ticket))setError(cause instanceof Error?cause.message:'取消失败')}finally{if(isCurrent(ticket))setBusy(false)}}
  const previewDelete=async(runId:number)=>{const ticket=begin();setBusy(true);setError(null);try{const value=await previewCosimRunDeletion(runId);if(isCurrent(ticket))setDeletion({runId,preview:value})}catch(cause){if(isCurrent(ticket)){setError(cause instanceof Error?cause.message:'读取删除影响失败');setDeletion(null)}}finally{if(isCurrent(ticket))setBusy(false)}}
  const confirmDelete=async()=>{if(!deletion)return;const ticket=begin();setBusy(true);setError(null);try{await deleteCosimRun(deletion.runId,deletion.preview.impactToken);if(!isCurrent(ticket))return;invalidateList();setRuns(values=>values.filter(run=>run.id!==deletion.runId));setDeletion(null);invalidatePreview();setPreview(null);notify('联合仿真运行已删除')}catch(cause){if(isCurrent(ticket)){setError(cause instanceof Error?cause.message:'删除失败');setDeletion(null)}}finally{if(isCurrent(ticket))setBusy(false)}}
  // 专用预览按 runId + 结果名定位并沿服务端 nextOffset 翻页；datasetId 留给统一结果工作台。
  const show=async(runId:number,dataset:string,offset=0,previous:number[]=[])=>{const ticket=beginPreview();try{const page=await cosimRunRows(runId,dataset,offset,20);if(!isPreviewCurrent(ticket))return;setPreview({runId,dataset,page});setPageOffsets(previous)}catch(cause){if(isPreviewCurrent(ticket))setError(cause instanceof Error?cause.message:'读取结果失败')}}
  return <section className="space-y-2 border-t pt-3">
    <div className="flex items-center gap-2"><h3 className="font-semibold">运行与结果</h3><button type="button" disabled={busy} onClick={()=>void start()} className="rounded bg-brand-600 px-3 py-1.5 text-white disabled:opacity-40">启动联合仿真</button></div>
    {error&&<div role="alert" className="rounded border border-red-200 bg-red-50 p-2 text-red-700">{error}</div>}
    {runs.length===0?<p className="text-slate-500">尚未运行。</p>:<div className="space-y-2">{runs.map(run=><div key={run.id} aria-label={`运行 ${run.id}`} className="rounded border p-2">
      <div className="flex flex-wrap items-center gap-2"><b>运行 #{run.id}</b><span className="rounded bg-slate-100 px-2 py-0.5">{run.status} · {run.stage}</span>
        {['queued','running'].includes(run.status)?<button type="button" disabled={busy} onClick={()=>void cancel(run.id)} className="ml-auto rounded border px-2 py-0.5">取消</button>:<button type="button" disabled={busy} onClick={()=>void previewDelete(run.id)} className="ml-auto rounded border px-2 py-0.5">删除运行</button>}
      </div>
      {run.error&&<p className="mt-1 text-red-700">{run.error.code}: {run.error.message}</p>}
      {run.datasets.length>0&&<ul className="mt-2 divide-y rounded border">{run.datasets.map(dataset=><li key={dataset.name} className="flex flex-wrap items-center gap-2 p-1">
        <span className="font-mono">{dataset.name}</span><span className="text-slate-500">{dataset.rowCount} 行 · {dataset.sizeBytes} B</span>
        {dataset.datasetId&&onOpenDataset&&<button type="button" onClick={()=>onOpenDataset(dataset.datasetId!)} className="ml-auto rounded border px-2 py-0.5">结果工作台</button>}
        <button type="button" onClick={()=>void show(run.id,dataset.name)} className="rounded border px-2 py-0.5">查看</button>
        <a href={cosimRunDownloadUrl(run.id,dataset.name)} className="rounded border px-2 py-0.5" download>下载</a>
      </li>)}</ul>}
    </div>)}</div>}
    {deletion&&<div className="rounded border border-amber-200 bg-amber-50 p-2">
      <b>删除运行 #{deletion.runId}</b>
      <ul className="mt-1 list-inside list-disc text-amber-900">
        <li>{deletion.preview.impact.resultCount} 个结果数据集（{deletion.preview.impact.resultBytes} B）</li>
        <li>{deletion.preview.impact.inputArtifactCount} 个冻结输入 artifact</li>
        <li>{deletion.preview.impact.derivedReferenceCount} 个下游派生引用，{deletion.preview.impact.promotedReferenceCount} 个提升资源引用</li>
      </ul>
      <p className="mt-1 text-amber-800">删除后运行和结果从工作台隐藏；冻结输入、结果和私有工作目录按引用释放，历史血缘保留 tombstone。</p>
      <div className="mt-2 flex gap-2"><button type="button" disabled={busy} onClick={()=>void confirmDelete()} className="rounded bg-red-600 px-2 py-0.5 text-white disabled:opacity-40">确认删除</button><button type="button" disabled={busy} onClick={()=>setDeletion(null)} className="rounded border px-2 py-0.5">保留运行</button></div>
    </div>}
    {preview&&<div className="rounded border p-2">
      <div className="flex items-center gap-2"><b>{preview.dataset}</b><button type="button" onClick={()=>{invalidatePreview();setPreview(null)}} className="ml-auto rounded border px-2 py-0.5">关闭预览</button></div>
      <div className="mt-2 flex gap-2"><button type="button" disabled={pageOffsets.length===0} onClick={()=>void show(preview.runId,preview.dataset,pageOffsets[pageOffsets.length-1],pageOffsets.slice(0,-1))}>上一页</button><span>起始行 {preview.page.offset}</span><button type="button" disabled={preview.page.nextOffset===null} onClick={()=>{if(preview.page.nextOffset!==null)void show(preview.runId,preview.dataset,preview.page.nextOffset,[...pageOffsets,preview.page.offset])}}>下一页</button></div>
      <div className="mt-2 overflow-x-auto"><table className="min-w-full text-left"><thead><tr>{preview.page.columns.map(column=><th key={column} className="border-b p-1">{column}</th>)}</tr></thead>
        <tbody>{preview.page.rows.map((row,index)=><tr key={index}>{row.map((value,column)=><td key={column} className="border-b p-1">{value===null?'-':String(value)}</td>)}</tr>)}</tbody></table></div>
    </div>}
  </section>
}
