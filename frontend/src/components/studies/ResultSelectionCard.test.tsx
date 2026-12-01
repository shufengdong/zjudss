import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import type { StudyResultCard } from '../../types'
import ResultSelectionCard from './ResultSelectionCard'

const card: StudyResultCard = {
  available: [
    {id: 'bus_voltage', name: 'bus_voltage', schemaRef: 'qsts_outputs.bus_voltage', description: '母线电压', recommended: true},
    {id: 'strategy_summary', name: 'strategy_summary', schemaRef: 'qsts_outputs.strategy_summary', description: '策略汇总', recommended: false},
    {id: 'strategy_step', name: 'strategy_step', schemaRef: 'qsts_outputs.strategy_step', description: '策略逐步审计', recommended: false},
  ],
  selected: ['bus_voltage', 'strategy_summary'],
  constraints: [],
}

describe('ResultSelectionCard', () => {
  it('keeps AOE sidecars unavailable until a strategy bundle is bound', () => {
    render(<ResultSelectionCard card={card} busy={false} strategyEnabled={false} onSave={vi.fn()} />)

    const sidecar = screen.getByRole('checkbox', {name: /strategy_summary/})
    expect(sidecar).toBeDisabled()
    expect(sidecar).not.toBeChecked()
    expect(screen.getAllByText('需要先选择 AOE 策略包')).toHaveLength(2)
  })

  it('saves AOE sidecars once a strategy bundle is enabled', () => {
    const onSave = vi.fn()
    render(<ResultSelectionCard card={card} busy={false} strategyEnabled onSave={onSave} />)

    const sidecar = screen.getByRole('checkbox', {name: /strategy_summary/})
    expect(sidecar).toBeEnabled()
    expect(sidecar).toBeChecked()
    fireEvent.click(screen.getByRole('button', {name: '确认结果'}))
    expect(onSave).toHaveBeenCalledWith(['bus_voltage', 'strategy_summary'])
  })
})
