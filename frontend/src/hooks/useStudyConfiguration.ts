import { useCallback, useEffect, useState } from 'react'
import { useRequestGate } from './useRequestGate'
import { ApiError, getStudyConfiguration } from '../api/client'
import type { StudyConfigurationView } from '../types'

const statusRank = (status: StudyConfigurationView['status']) => ({
  choosing_facade: 0, collecting_inputs: 1, ready_to_confirm: 2,
  confirmed: 3, invalidated: 3, cancelled: 3,
}[status])

export function useStudyConfiguration(initial:StudyConfigurationView){
  const {begin,isCurrent,invalidate}=useRequestGate()
  const[configuration,setConfiguration]=useState(initial),[busy,setBusy]=useState(false),[error,setError]=useState<string|null>(null)
  useEffect(()=>{invalidate();setBusy(false);setError(null)},[initial.id,initial.sessionId,initial.revision,initial.status,invalidate])
  // 确认可在 revision 不变时推进状态；SSE 回放同版旧卡时不能把已确认状态退回待确认。
  useEffect(()=>setConfiguration((current)=>{
    if(initial.id!==current.id||initial.revision>current.revision)return initial
    if(initial.revision<current.revision)return current
    if(initial.status===current.status||statusRank(initial.status)>statusRank(current.status))return initial
    return current
  }),[initial])
  const refresh=useCallback(async()=>{const ticket=begin();try{const value=await getStudyConfiguration(String(initial.id));if(!isCurrent(ticket))return null;setConfiguration(value);return value}catch(cause){if(isCurrent(ticket))throw cause;return null}finally{if(isCurrent(ticket))setBusy(false)}},[initial.id,begin,isCurrent])
  const mutate=useCallback(async(action:(current:StudyConfigurationView)=>Promise<StudyConfigurationView>)=>{
    const ticket=begin();setBusy(true);setError(null)
    try{const value=await action(configuration);if(!isCurrent(ticket))return null;setConfiguration(value);return value}
    catch(cause){
      if(!isCurrent(ticket))return null
      if(cause instanceof ApiError&&cause.code==='configuration_stale'){
        try{const latest=await getStudyConfiguration(String(initial.id));if(isCurrent(ticket)){setConfiguration(latest);setError('配置已更新，请确认最新内容后重试')}}
        catch(refreshCause){if(isCurrent(ticket))setError(refreshCause instanceof Error?refreshCause.message:'配置刷新失败')}
      }else setError(cause instanceof Error?cause.message:'配置更新失败')
      return null
    }finally{if(isCurrent(ticket))setBusy(false)}
  },[configuration,initial.id,begin,isCurrent])
  return{configuration,busy,error,refresh,mutate}
}
