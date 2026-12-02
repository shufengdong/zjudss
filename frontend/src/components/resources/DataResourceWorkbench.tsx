import { useCallback, useEffect, useMemo, useState } from 'react'
import { downloadDataResource, getDataResource, getDataResourceRows } from '../../api/client'
import { useRequestGate } from '../../hooks/useRequestGate'
import type { DataResourceRows, DataResourceView, ResultColumn } from '../../types'
import DataFrameTable from '../dataframes/DataFrameTable'

const columnsFrom=(resource:DataResourceView|null):ResultColumn[]=>Array.isArray(resource?.schema)?resource.schema.map((value,index)=>{const item=(value&&typeof value==='object'?value:{}) as Record<string,unknown>;return{name:String(item.name??`column_${index+1}`),dtype:String(item.dtype??item.dataType??'unknown'),nullable:item.nullable!==false,unit:typeof item.unit==='string'?item.unit:null}}):[]
const bundleSummary=(resource:DataResourceView|null)=>{
  const schema=(resource?.schema&&typeof resource.schema==='object'&&!Array.isArray(resource.schema)?resource.schema:{}) as Record<string,unknown>
  const models=Array.isArray(schema.models)?schema.models as Array<Record<string,unknown>>:[]
  return {schema,models}
}
export default function DataResourceWorkbench({resourceId,onClose}:{resourceId:string;onClose:()=>void}){
  const[resource,setResource]=useState<DataResourceView|null>(null),[page,setPage]=useState<DataResourceRows|null>(null),[loading,setLoading]=useState(true),[error,setError]=useState<string|null>(null)
  const{begin,isCurrent}=useRequestGate()
  useEffect(()=>{const request=begin();setResource(null);setPage(null);setLoading(true);setError(null)
    void getDataResource(resourceId,request.signal).then(async metadata=>{
      if(!isCurrent(request))return
      setResource(metadata)
      if(metadata.resourceKind==='aoe_strategy_bundle'){setLoading(false);return}
      const rows=await getDataResourceRows(resourceId,{limit:100},request.signal)
      if(isCurrent(request))setPage(rows)
    }).catch(cause=>{if(isCurrent(request))setError(cause instanceof Error?cause.message:'读取失败')}).finally(()=>{if(isCurrent(request))setLoading(false)})
  },[begin,isCurrent,resourceId])
  const loadMore=useCallback(async()=>{if(!page?.nextCursor||loading)return;const request=begin();setLoading(true);setError(null);try{const rows=await getDataResourceRows(resourceId,{cursor:page.nextCursor,limit:100},request.signal);if(rows.resourceId!==resourceId)throw new Error('数据文件分页已失效');if(isCurrent(request))setPage(previous=>previous?{...rows,rows:[...previous.rows,...rows.rows]}:rows)}catch(cause){if(isCurrent(request))setError(cause instanceof Error?cause.message:'读取失败')}finally{if(isCurrent(request))setLoading(false)}},[begin,isCurrent,loading,page?.nextCursor,resourceId])
  const saveStrategy=async()=>{
    if(!resource)return
    setError(null)
    try{
      const{blob,filename}=await downloadDataResource(resource.id,'normalized',`${resource.displayName}.zip`)
      const url=URL.createObjectURL(blob)
      try{const anchor=document.createElement('a');anchor.href=url;anchor.download=filename;anchor.click()}finally{URL.revokeObjectURL(url)}
    }catch(cause){setError(cause instanceof Error?cause.message:'下载失败')}
  }
  const columns=useMemo(()=>columnsFrom(resource),[resource])
  const bundle=resource?.resourceKind==='aoe_strategy_bundle'
  const{schema,models}=bundleSummary(resource)
  return <div className="fixed inset-0 z-[70] flex items-center justify-center bg-black/30 p-0 sm:p-8"><section role="dialog" aria-modal="true" aria-label="数据文件预览" className="flex h-full w-full max-w-6xl flex-col overflow-hidden bg-white sm:rounded-xl">
    <header className="flex items-center border-b px-4 py-3"><div><h2 className="font-semibold">{resource?.displayName??'数据文件'}</h2><p className="text-xs text-slate-400">{resource?.alias}</p></div><button type="button" aria-label="关闭数据文件预览" onClick={onClose} className="ml-auto p-2">×</button></header>
    {error&&<p role="alert" className="border-b border-red-100 bg-red-50 p-3 text-sm text-red-600">{error}</p>}
    {bundle?<div className="min-h-0 flex-1 space-y-3 overflow-auto p-4 text-xs">
      <div className="flex flex-wrap items-center gap-2"><b>AOE 策略包</b><span className="rounded bg-slate-100 px-2 py-0.5">{String(schema.manifestSchema??'unknown')} · policy {String(schema.policyVersion??'?')}</span>
        <button type="button" className="ml-auto rounded border px-2 py-1" onClick={()=>void saveStrategy()}>下载策略包</button></div>
      <p className="break-all text-slate-500">内容 hash：{String(schema.contentHash??'')}</p>
      <table className="min-w-full border-collapse text-left"><thead><tr><th className="border-b p-1">模型文件</th><th className="border-b p-1">SHA-256</th><th className="border-b p-1">字节</th></tr></thead>
        <tbody>{models.map((model,index)=><tr key={String(model.path??index)}><td className="border-b p-1 font-mono">{String(model.path??'')}</td><td className="border-b p-1 font-mono">{String(model.sha256??'').slice(0,16)}…</td><td className="border-b p-1">{String(model.sizeBytes??'')}</td></tr>)}</tbody></table>
      <p className="text-slate-500">points/case 由 manifest 声明并参与内容 hash；策略包发布后不可原地修改，更新请上传新策略包。</p>
    </div>:<div className="min-h-0 flex-1 overflow-auto"><DataFrameTable columns={columns} page={page} loading={loading} onMore={()=>void loadMore()}/>{loading&&!page&&<p className="p-4 text-sm text-slate-400">加载中…</p>}</div>}
  </section></div>
}
