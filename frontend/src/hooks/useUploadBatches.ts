import { useCallback, useEffect, useRef, useState } from 'react'
import {
  confirmUploadBatch, discardUploadBatch, getUploadBatch, updateUploadCandidates,
  updateUploadParseSettings, uploadBatchFiles, uploadScript,
} from '../api/client'
import type { CandidateDecision, ParseSettings, ReplacementAction, UploadBatchView, UploadCandidateView, WorkspaceDraft } from '../types'

export interface UploadEntry { id:string; name:string; relativePath?:string; status:'queued'|'uploading'|'accepted'|'failed'; error?:string }
const stableId=()=>crypto.randomUUID?.()??`${Date.now()}-${Math.random()}`
const tabularExtensions=new Set(['dss','dssbundle','rssbundle','zip','csv','xlsx','xls','parquet'])
const extension=(name:string)=>name.toLowerCase().split('.').pop()??''
const relativePath=(file:File)=>(file as File&{webkitRelativePath?:string}).webkitRelativePath??''
const terminal=new Set(['confirmed','failed','discarded','expired'])

export function classifyUploads(files:File[]){
  const directoryBatch=files.some(file=>relativePath(file)&&(tabularExtensions.has(extension(file.name))||relativePath(file).split('/').some(part=>part.toLowerCase().endsWith('.dssbundle')||part.toLowerCase().endsWith('.rssbundle'))))
  return{
    scripts:files.filter(file=>extension(file.name)==='rss'&&!(directoryBatch&&relativePath(file))),
    tabular:files.filter(file=>tabularExtensions.has(extension(file.name))||(directoryBatch&&Boolean(relativePath(file)))),
    unsupported:files.filter(file=>extension(file.name)!=='rss'&&!tabularExtensions.has(extension(file.name))&&!(directoryBatch&&relativePath(file))),
  }
}
export const selectableCandidateIds=(candidates:UploadCandidateView[])=>candidates.filter(candidate=>candidate.evidence?.hidden!==true).map(candidate=>candidate.id)

export function useUploadBatches(sessionId:string|null,draft:WorkspaceDraft|null|undefined,onChanged:()=>void,recoveryIds:string[]){
  const[queue,setQueue]=useState<UploadEntry[]>([])
  const[batches,setBatches]=useState<UploadBatchView[]>([])
  const generation=useRef(0),timers=useRef(new Map<string,number>()),operationIds=useRef(new Map<string,string>()),changed=useRef(onChanged)
  const batchStatus=useRef(new Map<string,UploadBatchView['status']>())
  const batchRequests=useRef(new Map<string,number>()),mutating=useRef(new Set<string>()),owner=useRef(sessionId)
  owner.current=sessionId
  changed.current=onChanged
  const recoveryKey=recoveryIds.join('\u0000')
  const active=useCallback((current:number)=>generation.current===current&&owner.current===sessionId,[sessionId])
  const merge=useCallback((batch:UploadBatchView)=>{if(batch.sessionId===owner.current){batchStatus.current.set(batch.id,batch.status);setBatches(items=>[batch,...items.filter(item=>item.id!==batch.id)])}},[])
  const stop=useCallback((id:string)=>{const timer=timers.current.get(id);if(timer!==undefined)window.clearTimeout(timer);timers.current.delete(id)},[])
  // 每个批次独立排队；同批次的新意图淘汰旧读写，其他批次继续执行。
  const beginBatch=useCallback((id:string)=>{stop(id);const request=(batchRequests.current.get(id)??0)+1;batchRequests.current.set(id,request);return request},[stop])
  const watch=useCallback((id:string)=>{
    const current=generation.current
    if(!active(current)||mutating.current.has(id))return
    const request=beginBatch(id)
    const poll=async()=>{try{const value=await getUploadBatch(id);if(!active(current)||batchRequests.current.get(id)!==request||value.sessionId!==sessionId)return;merge(value)
      if(!terminal.has(value.status))timers.current.set(id,window.setTimeout(()=>void poll(),500))
      else changed.current()
    }catch{/* durable message keeps the batch recoverable after refresh */}}
    void poll()
  },[active,beginBatch,merge,sessionId])
  useEffect(()=>()=>{generation.current+=1;timers.current.forEach(timer=>window.clearTimeout(timer))},[])
  useEffect(()=>{
    generation.current+=1;timers.current.forEach(timer=>window.clearTimeout(timer));timers.current.clear();operationIds.current.clear();batchRequests.current.clear();mutating.current.clear();batchStatus.current.clear();setQueue([]);setBatches([])
  },[sessionId])
  useEffect(()=>{
    if(!sessionId)return
    const current=generation.current
    for(const id of Array.from(new Set(recoveryKey?recoveryKey.split('\u0000'):[]))){if(mutating.current.has(id))continue;const request=batchRequests.current.get(id);void getUploadBatch(id).then(value=>{if(active(current)&&batchRequests.current.get(id)===request&&value.sessionId===sessionId){merge(value);if(!terminal.has(value.status))watch(value.id)}}).catch(()=>undefined)}
  },[sessionId,recoveryKey,active,merge,watch])
  const upload=useCallback(async(files:File[])=>{
    const current=generation.current
    if(!sessionId||files.length===0||!active(current))return
    const classified=classifyUploads(files)
    const entries=files.map(file=>({id:stableId(),name:file.name,relativePath:relativePath(file)||undefined,status:'queued' as const,file}))
    setQueue(entries.map(({file:_,...entry})=>entry))
    const mark=(ids:string[],status:UploadEntry['status'],error?:string)=>{if(active(current))setQueue(items=>items.map(item=>ids.includes(item.id)?{...item,status,error}:item))}
    const unsupported=entries.filter(item=>classified.unsupported.includes(item.file));mark(unsupported.map(item=>item.id),'failed','不支持的文件类型')
    for(const entry of entries.filter(item=>classified.scripts.includes(item.file))){if(!active(current))return;mark([entry.id],'uploading');try{await uploadScript(sessionId,entry.file);mark([entry.id],'accepted')}catch(cause){mark([entry.id],'failed',cause instanceof Error?cause.message:'上传失败')}}
    if(!active(current))return
    const tabular=entries.filter(item=>classified.tabular.includes(item.file))
    if(tabular.length){const ids=tabular.map(item=>item.id);mark(ids,'uploading');try{const accepted=await uploadBatchFiles(sessionId,stableId(),tabular.map(item=>({id:item.id,file:item.file,relativePath:item.relativePath})));if(!active(current))return;merge(accepted);mark(ids,'accepted');watch(accepted.id)}catch(cause){mark(ids,'failed',cause instanceof Error?cause.message:'上传失败')}}
  },[sessionId,active,merge,watch])
  const mutateBatch=useCallback(async<T,>(id:string,work:()=>Promise<T>,apply:(value:T)=>void)=>{
    const current=generation.current
    if(!active(current))return undefined
    const request=beginBatch(id),isCurrent=()=>active(current)&&batchRequests.current.get(id)===request
    mutating.current.add(id)
    try{const value=await work();if(!isCurrent())return undefined;mutating.current.delete(id);apply(value);return value}catch(cause){if(isCurrent()){mutating.current.delete(id);if(!terminal.has(batchStatus.current.get(id)??''))watch(id);throw cause}return undefined}finally{if(isCurrent())mutating.current.delete(id)}
  },[active,beginBatch,watch])
  const updateParseSettings=useCallback((id:string,settings:ParseSettings)=>mutateBatch(id,()=>updateUploadParseSettings(id,settings),value=>{merge(value);watch(id)}),[mutateBatch,merge,watch])
  const updateCandidates=useCallback((id:string,decisions:CandidateDecision[])=>mutateBatch(id,()=>updateUploadCandidates(id,decisions),merge),[mutateBatch,merge])
  const confirm=useCallback((id:string,decisions:CandidateDecision[],replacementAction?:ReplacementAction)=>mutateBatch(id,()=>{
    const expectedDraft=draft?{id:Number(draft.id),revision:draft.revision}:null,payloadKey=`${id}:${JSON.stringify({decisions,replacementAction,expectedDraft})}`,clientOperationId=operationIds.current.get(payloadKey)??stableId()
    operationIds.current.set(payloadKey,clientOperationId)
    return confirmUploadBatch(id,{decisions,replacementAction,expectedDraft,clientOperationId}).then(result=>({result,payloadKey}))
  },({payloadKey})=>{operationIds.current.delete(payloadKey);watch(id);changed.current()}).then(value=>value?.result),[draft?.id,draft?.revision,mutateBatch,watch])
  const discard=useCallback(async(id:string)=>{await mutateBatch(id,()=>discardUploadBatch(id),()=>{stop(id);batchStatus.current.set(id,'discarded');setBatches(items=>items.filter(item=>item.id!==id))})},[mutateBatch,stop])
  return{queue,batches,upload,addBatch:merge,watch,updateParseSettings,updateCandidates,confirm,discard}
}
