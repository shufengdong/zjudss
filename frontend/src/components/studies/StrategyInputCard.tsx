import {useEffect, useState} from 'react'
import type {StudyInputCard} from '../../types'

/**
 * QSTS 的第 34 个 AOE 策略输入：产品上可选，未选择时服务端生成 33 参数原生调用。
 */
export default function StrategyInputCard({input,busy,onSave}:{input:StudyInputCard;busy:boolean;onSave:(resourceId:string|null)=>void}){
  const current=input.binding.resourceId??''
  const[value,setValue]=useState(current)
  useEffect(()=>setValue(current),[current])
  return <section className="rounded-lg border p-3 text-xs" aria-label="AOE 策略输入">
    <h3 className="font-semibold">自定义控制策略（AOE）</h3>
    <p className="mt-1 text-slate-500">不选择策略包时按原生 QSTS 运行。启用策略时服务端要求 solution.control_mode=TIME、fault 为空且不选择 execution_trace。</p>
    {input.resourceOptions.length===0?<p className="mt-2 rounded bg-amber-50 p-2 text-amber-800">当前会话还没有策略包。请在上传入口提交包含 manifest.json、points.csv、case.json 和 models/*.csv 的策略包 ZIP。</p>:
      <select aria-label="AOE 策略包" value={value} onChange={event=>setValue(event.target.value)} className="mt-2 w-full rounded border px-2 py-1.5">
        <option value="">不使用策略（原生 QSTS）</option>
        {input.resourceOptions.map(option=><option key={option.resourceId} value={option.resourceId}>{option.displayName} · {option.alias} · {option.contentHash.slice(0,8)}</option>)}
      </select>}
    <button type="button" disabled={busy||value===current} onClick={()=>onSave(value||null)} className="mt-2 rounded bg-brand-500 px-3 py-1.5 text-white disabled:opacity-40">确认策略选择</button>
  </section>
}
