import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import type { StudyInputCard } from '../../types'
import StrategyInputCard from './StrategyInputCard'

const input = (overrides: Partial<StudyInputCard> = {}): StudyInputCard => ({
  inputId: 'strategy', alias: 'strategy', kind: 'data', schemaRef: 'frames.strategy',
  required: false, position: 34, binding: {resourceId: null}, resourceOptions: [], ...overrides,
})

const option = {
  resourceId: 'dr_voltage_cap', displayName: '电压控制策略', alias: 'voltage_cap',
  contentHash: '0123456789abcdef', rowCount: 0,
}

describe('StrategyInputCard', () => {
  it('explains how to add the first strategy bundle when none exist', () => {
    render(<StrategyInputCard input={input()} busy={false} onSave={vi.fn()} />)

    expect(screen.getByText(/当前会话还没有策略包/)).toBeInTheDocument()
    expect(screen.queryByRole('combobox', {name: 'AOE 策略包'})).not.toBeInTheDocument()
    expect(screen.getByRole('button', {name: '确认策略选择'})).toBeDisabled()
  })

  it('binds a strategy option and restores the native QSTS choice', () => {
    const onSave = vi.fn()
    const { rerender } = render(
      <StrategyInputCard input={input({resourceOptions: [option]})} busy={false} onSave={onSave} />,
    )

    const select = screen.getByRole('combobox', {name: 'AOE 策略包'})
    fireEvent.change(select, {target: {value: option.resourceId}})
    fireEvent.click(screen.getByRole('button', {name: '确认策略选择'}))
    expect(onSave).toHaveBeenLastCalledWith(option.resourceId)

    rerender(
      <StrategyInputCard
        input={input({resourceOptions: [option], binding: {resourceId: option.resourceId}})}
        busy={false}
        onSave={onSave}
      />,
    )
    fireEvent.change(screen.getByRole('combobox', {name: 'AOE 策略包'}), {target: {value: ''}})
    fireEvent.click(screen.getByRole('button', {name: '确认策略选择'}))
    expect(onSave).toHaveBeenLastCalledWith(null)
  })

  it('disables confirmation while a binding request is in flight', () => {
    render(
      <StrategyInputCard
        input={input({resourceOptions: [option], binding: {resourceId: option.resourceId}})}
        busy
        onSave={vi.fn()}
      />,
    )
    expect(screen.getByRole('button', {name: '确认策略选择'})).toBeDisabled()
  })
})
