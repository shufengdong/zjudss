import { useEffect, useState } from 'react'
import type { StudyResultCard } from '../../types'

const STRATEGY_SIDECARS = new Set(['strategy_summary', 'strategy_step', 'strategy_audit'])

export default function ResultSelectionCard({card,busy,strategyEnabled,onSave}:{card:StudyResultCard;busy:boolean;strategyEnabled:boolean;onSave:(values:string[])=>void}){
  const[selected,setSelected]=useState(card.selected)
  useEffect(()=>setSelected(card.selected.filter(id=>strategyEnabled||!STRATEGY_SIDECARS.has(id))),[card.selected,strategyEnabled])
  return <section className="rounded-lg border p-3 text-xs">
    <h3 className="font-semibold">选择结果数据集</h3>
    <div className="mt-2 space-y-2">{card.available.map(result=>{
      const unavailable = STRATEGY_SIDECARS.has(result.id) && !strategyEnabled
      return <label key={result.id} className={`flex gap-2 ${unavailable?'text-slate-400':''}`}>
        <input type="checkbox" disabled={unavailable} checked={selected.includes(result.id)} onChange={event=>setSelected(values=>event.target.checked?[...values,result.id]:values.filter(value=>value!==result.id))}/>
        <span><b>{result.name}</b>{result.recommended?'（推荐）':''}<span className="block text-slate-500">{unavailable?'需要先选择 AOE 策略包':result.description}</span></span>
      </label>
    })}</div>
    <button disabled={busy||selected.length===0} onClick={()=>onSave(selected)} className="mt-3 rounded bg-brand-500 px-3 py-1.5 text-white">确认结果</button>
  </section>
}
