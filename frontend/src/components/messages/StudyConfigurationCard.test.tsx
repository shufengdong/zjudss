import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import {
  ApiError,
  confirmStudyConfiguration,
  getStudyConfiguration,
  selectStudyFacade,
  selectStudyResults,
  updateStudyStruct,
} from '../../api/client'
import type { SchemaFieldContract, StudyConfigMessage, StudyConfigurationView, StudyInputCard } from '../../types'
import StudyConfigurationCard from './StudyConfigurationCard'

vi.mock('../../api/client', async (importOriginal) => ({
  ...await importOriginal<typeof import('../../api/client')>(),
  bindStudyResource: vi.fn(), confirmStudyConfiguration: vi.fn(), getStudyConfiguration: vi.fn(),
  mapStudyResource: vi.fn(), selectStudyFacade: vi.fn(), selectStudyResults: vi.fn(), updateStudyStruct: vi.fn(),
}))

const card = (overrides: Partial<SchemaFieldContract>): SchemaFieldContract => ({
  name: 'value', dtype: { kind: 'primitive', name: 'str' }, required: false, nullable: true,
  unit: 'not_applicable', card: {
    default: { state: 'omitted' }, unit: { state: 'not_applicable' },
    range: { state: 'not_applicable' }, enum: { state: 'not_applicable', values: [], caseInsensitive: false },
    visibleWhen: { state: 'always' }, enabledWhen: { state: 'always' },
  }, ...overrides,
})
const configuration = (overrides: Partial<StudyConfigurationView> = {}): StudyConfigurationView => ({
  id: 41, sessionId: 3, status: 'choosing_facade', revision: 7, engineSnapshotId: 'snapshot-4',
  facade: {
    id: 'newton', function: 'newton_raphson_pf', family: 'power-flow', title: '牛顿法潮流',
    description: '适用于一般网络。', differences: ['支持有环网络', '按用户指定方法求解'],
    inputs: [], results: [], resultConstraints: [], contractHash: 'contract',
  }, intent: {}, inputs: [], results: { available: [], selected: [], constraints: [] }, ...overrides,
})
const message = (value: StudyConfigurationView): StudyConfigMessage => ({
  id: 'message-1', type: 'study-config', timestamp: '2026-01-01T00:00:00Z', revision: value.revision,
  card: { configurationId: String(value.id), revision: value.revision, state: value.status, actionCard: value },
})

const algorithmField = (overrides: Partial<SchemaFieldContract> = {}): SchemaFieldContract => card({
  name: 'algorithm',
  card: { ...card({}).card!, enum: { state: 'values', values: ['normal', 'current_injection', 'radial', 'newton'], caseInsensitive: true } },
  ...overrides,
})
const algorithmInput = (overrides: Partial<StudyInputCard> = {}): StudyInputCard => ({
  inputId: 'para', alias: 'para', kind: 'struct', schemaRef: 'frames.para', required: true, position: 21,
  binding: { resourceId: null }, resourceOptions: [],
  structCard: { schemaRef: 'frames.para', fields: [algorithmField()], values: {} },
  ...overrides,
})

describe('StudyConfigurationCard', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    window.sessionStorage.clear()
  })

  it('shows mutation errors without reporting success from the previous render', async () => {
    const notify = vi.fn()
    vi.mocked(selectStudyFacade).mockRejectedValue(new Error('保存被拒绝'))
    render(<StudyConfigurationCard message={message(configuration())} notify={notify} />)
    fireEvent.click(screen.getByRole('button', { name: '选择此方法' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('保存被拒绝')
    expect(notify).not.toHaveBeenCalledWith('方法已选定 ✓')
  })

  it.each(['Normal', ' CURRENT_INJECTION ', 'radial', 'NEWTON'])('显示算法枚举 %s 且保存时保留源字符串', async (algorithm) => {
    const input = algorithmInput({ structCard: { schemaRef: 'frames.para', fields: [algorithmField()], values: { algorithm } } })
    const current = configuration({ status: 'collecting_inputs', inputs: [input] })
    vi.mocked(updateStudyStruct).mockResolvedValue({ ...current, revision: 8 })
    render(<StudyConfigurationCard message={message(current)} notify={vi.fn()} />)
    expect(screen.getByLabelText('algorithm')).toHaveValue(algorithm.trim().toLowerCase())
    fireEvent.click(screen.getByRole('button', { name: '应用参数' }))
    await waitFor(() => expect(updateStudyStruct).toHaveBeenCalledWith('41', 'para', {
      expectedRevision: 7, values: { algorithm },
    }))
  })

  it('starts expanded and can collapse and restore the current confirmation controls', () => {
    const ready = configuration({ status: 'ready_to_confirm' })
    render(<StudyConfigurationCard message={message(ready)} notify={vi.fn()} />)

    const collapse = screen.getByRole('button', { name: '收起研究配置' })
    expect(collapse).toHaveAttribute('aria-expanded', 'true')
    expect(screen.getByText('修订 7 · 待确认')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: '确认并生成脚本' })).toBeInTheDocument()

    fireEvent.click(collapse)
    expect(screen.getByText('已收起，展开后可继续配置或确认')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: '确认并生成脚本' })).not.toBeInTheDocument()
    expect(window.sessionStorage.getItem('study-configuration:41:collapsed')).toBe('true')

    const expand = screen.getByRole('button', { name: '展开研究配置' })
    expect(expand).toHaveAttribute('aria-expanded', 'false')
    fireEvent.click(expand)
    expect(screen.getByText('修订 7 · 待确认')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: '确认并生成脚本' })).toBeInTheDocument()
    expect(window.sessionStorage.getItem('study-configuration:41:collapsed')).toBeNull()
  })

  it('keeps a collapsed preference across remounts and newer revisions', () => {
    const ready = configuration({ status: 'ready_to_confirm' })
    const first = render(<StudyConfigurationCard message={message(ready)} notify={vi.fn()} />)
    fireEvent.click(screen.getByRole('button', { name: '收起研究配置' }))
    first.unmount()

    const revised = { ...ready, revision: 8 }
    render(<StudyConfigurationCard message={message(revised)} notify={vi.fn()} />)

    expect(screen.getByRole('button', { name: '展开研究配置' })).toHaveAttribute('aria-expanded', 'false')
    expect(screen.getByText('修订 8 · 待确认')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: '确认并生成脚本' })).not.toBeInTheDocument()
  })

  it('automatically expands a collapsed card when a mutation reports a stale configuration', async () => {
    const current = configuration()
    let rejectMutation: ((reason: unknown) => void) | undefined
    vi.mocked(selectStudyFacade).mockReturnValue(new Promise((_resolve, reject) => {
      rejectMutation = reject
    }))
    vi.mocked(getStudyConfiguration).mockResolvedValue({ ...current, revision: 8 })
    render(<StudyConfigurationCard message={message(current)} notify={vi.fn()} />)

    fireEvent.click(screen.getByRole('button', { name: '选择此方法' }))
    fireEvent.click(screen.getByRole('button', { name: '收起研究配置' }))
    expect(screen.queryByRole('button', { name: '选择此方法' })).not.toBeInTheDocument()
    await act(async () => rejectMutation?.(new ApiError(409, '配置已过期', 'configuration_stale')))

    expect(await screen.findByRole('alert')).toHaveTextContent('配置已更新，请确认最新内容后重试')
    expect(screen.getByRole('button', { name: '收起研究配置' })).toHaveAttribute('aria-expanded', 'true')
    expect(screen.getByRole('button', { name: '选择此方法' })).toBeInTheDocument()
    expect(window.sessionStorage.getItem('study-configuration:41:collapsed')).toBeNull()
  })

  it('keeps terminal configuration cards compact without a collapse control', () => {
    const confirmed = render(<StudyConfigurationCard message={message(configuration({ status: 'confirmed' }))} notify={vi.fn()} />)
    expect(screen.getByText('研究配置 #41：已确认')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /研究配置/ })).not.toBeInTheDocument()
    confirmed.unmount()

    render(<StudyConfigurationCard message={message(configuration({ status: 'cancelled' }))} notify={vi.fn()} />)
    expect(screen.getByText('研究配置 #41：已取消')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /研究配置/ })).not.toBeInTheDocument()
  })

  it('applies same-revision confirmed events without allowing a delayed ready card to regress', () => {
    const ready = configuration({ status: 'ready_to_confirm' })
    const view = render(<StudyConfigurationCard message={message(ready)} notify={vi.fn()} />)
    expect(screen.getByRole('button', { name: '确认并生成脚本' })).toBeInTheDocument()

    const confirmed = configuration({ status: 'confirmed', revision: ready.revision })
    view.rerender(<StudyConfigurationCard message={message(confirmed)} notify={vi.fn()} />)
    expect(screen.getByText('研究配置 #41：已确认')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: '确认并生成脚本' })).not.toBeInTheDocument()

    view.rerender(<StudyConfigurationCard message={message(ready)} notify={vi.fn()} />)
    expect(screen.getByText('研究配置 #41：已确认')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: '确认并生成脚本' })).not.toBeInTheDocument()
  })

  it('explains the selected facade differences and sends the current revision', async () => {
    const next = configuration({ status: 'collecting_inputs', revision: 8 })
    vi.mocked(selectStudyFacade).mockResolvedValue(next)
    render(<StudyConfigurationCard message={message(configuration())} notify={vi.fn()} />)
    expect(screen.getByText('支持有环网络')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: '选择此方法' }))
    await waitFor(() => expect(selectStudyFacade).toHaveBeenCalledWith('41', 7, 'newton'))
  })

  it('renders bool, semantic number, enum, string, date and unit fields and preserves typed values', async () => {
    const fields = [
      card({ name: 'enabled', dtype: { kind: 'primitive', name: 'bool' } }),
      card({ name: 'max_iter', dtype: { kind: 'semantic', name: 'u32_semantics' } }),
      card({ name: 'method', card: { ...card({}).card!, enum: { state: 'values', values: ['exact', 'modified'], caseInsensitive: false } } }),
      card({ name: 'label' }),
      card({ name: 'start_at', dtype: { kind: 'semantic', name: 'datetime' } }),
      card({ name: 'frequency', dtype: { kind: 'primitive', name: 'f64' }, unit: 'Hz', card: { ...card({}).card!, unit: { state: 'value', value: 'Hz' } } }),
    ]
    const current = configuration({
      status: 'collecting_inputs', inputs: [{
        inputId: 'para', alias: 'para', kind: 'struct', schemaRef: 'frames.para', required: true, position: 1,
        binding: { resourceId: 'resource-7' }, resourceOptions: [],
        structCard: { schemaRef: 'frames.para', fields, values: { enabled: true, max_iter: 20, method: 'exact', label: 'case', start_at: '2026-01-01T00:00', frequency: 50 } },
      }],
    })
    vi.mocked(updateStudyStruct).mockResolvedValue({ ...current, revision: 8 })
    render(<StudyConfigurationCard message={message(current)} notify={vi.fn()} />)
    expect(screen.getByLabelText(/enabled/)).toHaveAttribute('type', 'checkbox')
    expect(screen.getByLabelText(/max_iter/)).toHaveAttribute('type', 'number')
    expect(screen.getByLabelText(/method/).tagName).toBe('SELECT')
    expect(screen.getByLabelText(/label/)).toHaveAttribute('type', 'text')
    expect(screen.getByLabelText(/start_at/)).toHaveAttribute('type', 'datetime-local')
    expect(screen.getByLabelText(/frequency \(Hz\)/)).toHaveValue(50)
    fireEvent.change(screen.getByLabelText(/max_iter/), { target: { value: '30' } })
    fireEvent.click(screen.getByRole('button', { name: '应用参数' }))
    await waitFor(() => expect(updateStudyStruct).toHaveBeenCalled())
    expect(vi.mocked(updateStudyStruct).mock.calls[0][2]).toEqual({
      expectedRevision: 7,
      values: expect.objectContaining({ max_iter: 30 }),
    })
    expect(screen.queryByLabelText('参数资源保存方式')).not.toBeInTheDocument()
  })

  it('describes bound template edits as run overrides and omits server-owned selectors', async () => {
    const current = configuration({
      status: 'collecting_inputs', inputs: [{
        inputId: 'para', alias: 'para', kind: 'struct', schemaRef: 'frames.para', required: true, position: 1,
        binding: { resourceId: 'resource-7', mapping: { baselineValues: { max_iter: 20, tolerance: 0.001, result: null } } },
        resourceOptions: [],
        structCard: {
          schemaRef: 'frames.para',
          fields: [
            card({ name: 'max_iter', dtype: { kind: 'primitive', name: 'u32' } }),
            card({ name: 'tolerance', dtype: { kind: 'primitive', name: 'f64' } }),
            card({ name: 'result' }),
          ],
          values: { max_iter: 30, tolerance: 0.0001, result: 'bus_voltage' },
          resultSelectorFields: ['result'],
        },
      }],
    })
    vi.mocked(updateStudyStruct).mockResolvedValue({ ...current, revision: 8 })
    render(<StudyConfigurationCard message={message(current)} notify={vi.fn()} />)

    expect(screen.getByText('本次运行覆盖：max_iter、tolerance；不会修改参数模板')).toBeInTheDocument()
    expect(screen.queryByLabelText('参数资源保存方式')).not.toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: '应用参数' }))
    await waitFor(() => expect(updateStudyStruct).toHaveBeenCalledWith('41', 'para', {
      expectedRevision: 7,
      values: { max_iter: 30, tolerance: 0.0001 },
    }))
  })

  it('explains that source-less Struct values stay private to the study', () => {
    const current = configuration({
      status: 'collecting_inputs', inputs: [{
        inputId: 'para', alias: 'para', kind: 'struct', schemaRef: 'frames.para', required: true, position: 1,
        binding: { resourceId: null }, resourceOptions: [],
        structCard: { schemaRef: 'frames.para', fields: [card({ name: 'max_iter' })], values: { max_iter: 20 } },
      }],
    })
    render(<StudyConfigurationCard message={message(current)} notify={vi.fn()} />)

    expect(screen.getByText('使用目录默认值；保存后仅用于本次研究')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: '应用参数' })).toBeInTheDocument()
  })

  it('requires every catalog-required Struct field before confirming parameters', () => {
    const current = configuration({
      status: 'collecting_inputs', inputs: [{
        inputId: 'para', alias: 'para', kind: 'struct', schemaRef: 'frames.para', required: true, position: 1,
        binding: { resourceId: null }, resourceOptions: [],
        structCard: { schemaRef: 'frames.para', fields: [card({ name: 'base_frequency_hz', required: true, nullable: false, dtype: { kind: 'primitive', name: 'f64' } })], values: {} },
      }],
    })
    render(<StudyConfigurationCard message={message(current)} notify={vi.fn()} />)
    const confirm = screen.getByRole('button', { name: '应用参数' })
    expect(confirm).toBeDisabled()
    fireEvent.change(screen.getByLabelText(/base_frequency_hz/), { target: { value: '50' } })
    expect(confirm).toBeEnabled()
  })

  it('hides server-managed result selector fields from Struct editing', async () => {
    const current = configuration({
      status: 'collecting_inputs', inputs: [{
        inputId: 'para', alias: 'para', kind: 'struct', schemaRef: 'frames.para', required: true, position: 1,
        binding: { resourceId: 'resource-7', mapping: { baselineValues: { max_iter: 20, result: null } } }, resourceOptions: [],
        structCard: {
          schemaRef: 'frames.para',
          fields: [card({ name: 'max_iter', dtype: { kind: 'primitive', name: 'u32' } }), card({ name: 'result', required: true })],
          values: { max_iter: 20, result: 'bus_voltage' },
          resultSelectorFields: ['result'],
        },
      }],
    })
    vi.mocked(updateStudyStruct).mockResolvedValue({ ...current, revision: 8 })
    render(<StudyConfigurationCard message={message(current)} notify={vi.fn()} />)

    expect(screen.getByLabelText(/max_iter/)).toBeInTheDocument()
    expect(screen.queryByLabelText(/^result/)).not.toBeInTheDocument()
    expect(screen.getByText('结果字段由结果选择自动写入')).toBeInTheDocument()
    expect(screen.getByText('当前值来自参数模板；本次研究不会修改模板')).toBeInTheDocument()
    fireEvent.change(screen.getByLabelText(/max_iter/), { target: { value: '30' } })
    fireEvent.click(screen.getByRole('button', { name: '应用参数' }))
    await waitFor(() => expect(updateStudyStruct).toHaveBeenCalledWith('41', 'para', {
      expectedRevision: 7,
      values: { max_iter: 30 },
    }))
  })

  it('asks for an ambiguous Struct resource before showing its parameter editor', () => {
    const current = configuration({
      status: 'collecting_inputs', inputs: [{
        inputId: 'para', alias: 'para', kind: 'struct', schemaRef: 'frames.para', required: true, position: 1,
        binding: { resourceId: null, mapping: { selectionRequired: true } },
        resourceOptions: [
          { resourceId: 'resource-1', displayName: '参数一', alias: 'para_one', contentHash: 'a', rowCount: 1 },
          { resourceId: 'resource-2', displayName: '参数二', alias: 'para_two', contentHash: 'b', rowCount: 1 },
        ],
        structCard: { schemaRef: 'frames.para', fields: [card({ name: 'max_iter' })], values: { max_iter: 20 }, resultSelectorFields: [] },
      }],
    })
    render(<StudyConfigurationCard message={message(current)} notify={vi.fn()} />)

    expect(screen.getByRole('button', { name: '确认文件' })).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: '应用参数' })).not.toBeInTheDocument()
  })

  it('renders resolved non-Struct inputs as compact ready rows', () => {
    const current = configuration({
      status: 'collecting_inputs', inputs: [{
        inputId: 'load_profile', alias: 'load_profile', kind: 'data', schemaRef: 'frames.load_profile', required: true, position: 1,
        binding: { resourceId: 'resource-7' },
        resourceOptions: [{ resourceId: 'resource-7', displayName: '负荷曲线', alias: 'load_profile', contentHash: 'a', rowCount: 24 }],
      }],
    })
    render(<StudyConfigurationCard message={message(current)} notify={vi.fn()} />)

    expect(screen.getByText('已就绪')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: '确认文件' })).not.toBeInTheDocument()
    expect(screen.queryByRole('button', { name: '生成映射资源' })).not.toBeInTheDocument()
  })

  it('reserves column mapping for an unresolved Data input', () => {
    const current = configuration({
      status: 'collecting_inputs', inputs: [{
        inputId: 'load_profile', alias: 'load_profile', kind: 'data', schemaRef: 'frames.load_profile', required: true, position: 1,
        binding: { resourceId: null }, resourceOptions: [],
      }],
    })
    render(<StudyConfigurationCard message={message(current)} notify={vi.fn()} />)
    expect(screen.getByRole('button', { name: '生成映射资源' })).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: '确认文件' })).not.toBeInTheDocument()
  })

  it('keeps durable Struct cards without resultSelectorFields renderable', () => {
    const current = configuration({
      status: 'collecting_inputs', inputs: [{
        inputId: 'para', alias: 'para', kind: 'struct', schemaRef: 'frames.para', required: true, position: 1,
        binding: { resourceId: 'resource-7' }, resourceOptions: [],
        structCard: { schemaRef: 'frames.para', fields: [card({ name: 'result' })], values: { result: 'bus_voltage' } },
      }],
    })
    render(<StudyConfigurationCard message={message(current)} notify={vi.fn()} />)
    expect(screen.getByLabelText(/^result/)).toHaveValue('bus_voltage')
  })

  it('keeps pending run-private Struct overrides visible after the configuration is reloaded', async () => {
    const current = configuration({
      status: 'collecting_inputs', inputs: [{
        inputId: 'para', alias: 'para', kind: 'struct', schemaRef: 'frames.para', required: true, position: 1,
        binding: { resourceId: 'resource-7', mapping: { baselineValues: { base_frequency_hz: null, max_iter: 20 }, replacementAction: null } },
        resourceOptions: [],
        structCard: {
          schemaRef: 'frames.para',
          fields: [
            card({ name: 'base_frequency_hz', required: true, nullable: false, dtype: { kind: 'primitive', name: 'f64' } }),
            card({ name: 'max_iter', dtype: { kind: 'primitive', name: 'u32' } }),
          ],
          values: { base_frequency_hz: 50, max_iter: 20 },
        },
      }],
    })
    vi.mocked(updateStudyStruct).mockResolvedValue({ ...current, status: 'ready_to_confirm', revision: 8 })
    render(<StudyConfigurationCard message={message(current)} notify={vi.fn()} />)
    expect(screen.getByText('本次运行覆盖：base_frequency_hz；不会修改参数模板')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: '应用参数' }))
    await waitFor(() => expect(updateStudyStruct).toHaveBeenCalled())
    expect(vi.mocked(updateStudyStruct).mock.calls[0][2]).not.toHaveProperty('replacementAction')
  })

  it('shows the final confirmation after saving the last required parameter', async () => {
    const current = configuration({
      status: 'collecting_inputs', inputs: [{
        inputId: 'para', alias: 'para', kind: 'struct', schemaRef: 'frames.para', required: true, position: 1,
        binding: { resourceId: null }, resourceOptions: [],
        structCard: { schemaRef: 'frames.para', fields: [card({ name: 'base_frequency_hz', required: true, nullable: false, dtype: { kind: 'primitive', name: 'f64' } })], values: {} },
      }],
    })
    vi.mocked(updateStudyStruct).mockResolvedValue({ ...current, status: 'ready_to_confirm', revision: 8 })
    render(<StudyConfigurationCard message={message(current)} notify={vi.fn()} />)
    fireEvent.change(screen.getByLabelText(/base_frequency_hz/), { target: { value: '50' } })
    fireEvent.click(screen.getByRole('button', { name: '应用参数' }))
    expect(await screen.findByRole('button', { name: '确认并生成脚本' })).toBeInTheDocument()
  })

  it('refreshes a stale configuration and shows the server error without confirming', async () => {
    const current = configuration()
    vi.mocked(selectStudyFacade).mockRejectedValue(new ApiError(409, '配置已过期', 'configuration_stale'))
    vi.mocked(getStudyConfiguration).mockResolvedValue({ ...current, revision: 8 })
    render(<StudyConfigurationCard message={message(current)} notify={vi.fn()} />)
    fireEvent.click(screen.getByRole('button', { name: '选择此方法' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('配置已更新，请确认最新内容后重试')
    expect(getStudyConfiguration).toHaveBeenCalledWith('41')
    expect(screen.queryByRole('button', { name: '确认并生成脚本' })).not.toBeInTheDocument()
  })

  it('ready-to-confirm configurations can change results before final confirmation', async () => {
    const available = [
      { id: 'bus_voltage', name: 'bus_voltage', schemaRef: 'outputs.bus_voltage', description: '母线电压', recommended: true },
      { id: 'summary', name: 'summary', schemaRef: 'outputs.summary', description: '执行摘要', recommended: false },
    ]
    const ready = configuration({
      status: 'ready_to_confirm',
      results: { available, selected: ['bus_voltage'], constraints: [] },
    })
    vi.mocked(selectStudyResults).mockResolvedValue({
      ...ready,
      revision: 8,
      results: { ...ready.results, selected: ['bus_voltage', 'summary'] },
    })

    render(<StudyConfigurationCard message={message(ready)} notify={vi.fn()} />)

    expect(screen.getByRole('checkbox', { name: /bus_voltage/ })).toBeChecked()
    expect(screen.getByRole('checkbox', { name: /summary/ })).not.toBeChecked()
    expect(screen.getByRole('button', { name: '确认并生成脚本' })).toBeInTheDocument()
    fireEvent.click(screen.getByRole('checkbox', { name: /summary/ }))
    fireEvent.click(screen.getByRole('button', { name: '确认结果' }))

    await waitFor(() => expect(selectStudyResults).toHaveBeenCalledWith('41', 7, ['bus_voltage', 'summary']))
    expect(await screen.findByText('修订 8 · 待确认')).toBeInTheDocument()
    expect(screen.getByText('bus_voltage、summary')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: '确认并生成脚本' })).toBeInTheDocument()
  })

  it('labels Struct differences as run overrides in the final summary', () => {
    const ready = configuration({
      status: 'ready_to_confirm',
      inputs: [{
        inputId: 'para', alias: 'para', kind: 'struct', schemaRef: 'frames.para', required: true, position: 1,
        binding: { resourceId: 'resource-7', mapping: { baselineValues: { max_iter: 20 } } },
        resourceOptions: [{ resourceId: 'resource-7', displayName: '牛顿参数', alias: 'para', contentHash: 'a', rowCount: 1 }],
        structCard: { schemaRef: 'frames.para', fields: [card({ name: 'max_iter' })], values: { max_iter: 30 }, resultSelectorFields: [] },
      }],
    })
    render(<StudyConfigurationCard message={message(ready)} notify={vi.fn()} />)

    expect(screen.getByText(/牛顿参数（para） · 运行覆盖：max_iter/)).toBeInTheDocument()
    expect(screen.queryByText(/覆盖当前资源|另存/)).not.toBeInTheDocument()
  })

  it('offers generation only for the complete summary and confirms explicitly', async () => {
    const ready = configuration({ status: 'ready_to_confirm' })
    vi.mocked(confirmStudyConfiguration).mockResolvedValue({
      id: 1, sessionId: 3, configurationId: 41, configurationRevision: 7, sourceWorkflowId: null,
      status: 'queued', correctionBudget: 3, correctionsUsed: 0, progressMessageId: 1,
      finalScriptResourceId: null, runId: 5, scriptMessageId: null, error: null, attempts: [],
      outputDatasetIds: [],
      createdAt: '2026-01-01T00:00:00Z', updatedAt: '2026-01-01T00:00:00Z', finishedAt: null,
    })
    render(<StudyConfigurationCard message={message(ready)} notify={vi.fn()} />)
    fireEvent.click(screen.getByRole('button', { name: '确认并生成脚本' }))
    await waitFor(() => expect(confirmStudyConfiguration).toHaveBeenCalledWith('41', 7, expect.any(String)))
  })

  it('routes the 34th strategy input to the AOE card and gates sidecar results', () => {
    const collecting = configuration({
      status: 'collecting_inputs',
      inputs: [{
        inputId: 'strategy', alias: 'strategy', kind: 'data', schemaRef: 'frames.strategy',
        required: false, position: 34, binding: {resourceId: null},
        resourceOptions: [{resourceId: 'dr_strategy', displayName: '电压策略', alias: 'voltage_cap', contentHash: '0123456789abcdef', rowCount: 0}],
      }],
      results: {
        available: [
          {id: 'bus_voltage', name: 'bus_voltage', schemaRef: 'qsts_outputs.bus_voltage', description: '母线电压', recommended: true},
          {id: 'strategy_summary', name: 'strategy_summary', schemaRef: 'qsts_outputs.strategy_summary', description: '策略汇总', recommended: false},
        ],
        selected: ['bus_voltage'], constraints: [],
      },
    })
    render(<StudyConfigurationCard message={message(collecting)} notify={vi.fn()} />)

    expect(screen.getByText('自定义控制策略（AOE）')).toBeInTheDocument()
    expect(screen.getByRole('combobox', {name: 'AOE 策略包'})).toBeInTheDocument()
    expect(screen.getByRole('checkbox', {name: /strategy_summary/})).toBeDisabled()
  })

  it('keeps the optional strategy selector available at ready_to_confirm', () => {
    const ready = configuration({
      status: 'ready_to_confirm',
      inputs: [{
        inputId: 'strategy', alias: 'strategy', kind: 'data', schemaRef: 'frames.strategy',
        required: false, position: 34, binding: {resourceId: null},
        resourceOptions: [{resourceId: 'dr_strategy', displayName: '电压策略', alias: 'voltage_cap', contentHash: '0123456789abcdef', rowCount: 0}],
      }],
      results: {
        available: [
          {id: 'bus_voltage', name: 'bus_voltage', schemaRef: 'qsts_outputs.bus_voltage', description: '母线电压', recommended: true},
        ],
        selected: ['bus_voltage'], constraints: [],
      },
    })
    render(<StudyConfigurationCard message={message(ready)} notify={vi.fn()} />)

    expect(screen.getByText('自定义控制策略（AOE）')).toBeInTheDocument()
    expect(screen.getByRole('button', {name: '确认并生成脚本'})).toBeInTheDocument()
  })

  it.each(['collecting_inputs', 'ready_to_confirm'] as const)('在 %s 保留普通参数编辑并按最新 revision 保存算法', async (status) => {
    let current = configuration({ status, inputs: [algorithmInput()] })
    vi.mocked(updateStudyStruct).mockImplementation(async (_id, _inputId, update) => {
      current = { ...current, revision: current.revision + 1, inputs: [{ ...current.inputs[0], structCard: { ...current.inputs[0].structCard!, values: update.values } }] }
      return current
    })
    render(<StudyConfigurationCard message={message(current)} notify={vi.fn()} />)

    const algorithm = screen.getByRole('combobox', { name: 'algorithm' })
    expect(algorithm).toHaveValue('')
    for (const [index, value] of ['normal', 'current_injection', 'newton'].entries()) {
      fireEvent.change(algorithm, { target: { value } })
      fireEvent.click(screen.getByRole('button', { name: '应用参数' }))
      await waitFor(() => expect(updateStudyStruct).toHaveBeenLastCalledWith('41', 'para', { expectedRevision: 7 + index, values: { algorithm: value } }))
      await waitFor(() => expect(screen.getByRole('button', { name: '应用参数' })).toBeEnabled())
      expect(algorithm).toHaveValue(value)
    }
    expect(confirmStudyConfiguration).not.toHaveBeenCalled()
  })

  it.each([null, 'resource-7'])('清除可选算法时移除有效字段并交由引擎决定：%s', async (resourceId) => {
    const current = configuration({ status: 'collecting_inputs', inputs: [algorithmInput({
      binding: { resourceId, mapping: { baselineValues: { algorithm: 'newton' } } },
      structCard: { schemaRef: 'frames.para', fields: [algorithmField()], values: { algorithm: 'current_injection' } },
    })] })
    vi.mocked(updateStudyStruct).mockResolvedValue({ ...current, revision: 8 })
    render(<StudyConfigurationCard message={message(current)} notify={vi.fn()} />)

    expect(screen.getByRole('option', { name: '未指定（由引擎决定）' })).toHaveValue('')
    fireEvent.change(screen.getByRole('combobox', { name: 'algorithm' }), { target: { value: '' } })
    fireEvent.click(screen.getByRole('button', { name: '应用参数' }))
    await waitFor(() => expect(updateStudyStruct).toHaveBeenCalledWith('41', 'para', { expectedRevision: 7, values: {} }))
  })

  it('恢复目录默认值时清除默认省略的算法覆盖', async () => {
    const current = configuration({ status: 'collecting_inputs', inputs: [algorithmInput({
      structCard: { schemaRef: 'frames.para', fields: [algorithmField()], values: { algorithm: 'newton' } },
    })] })
    vi.mocked(updateStudyStruct).mockResolvedValue({ ...current, revision: 8 })
    render(<StudyConfigurationCard message={message(current)} notify={vi.fn()} />)

    fireEvent.click(screen.getByRole('button', { name: '恢复默认' }))
    expect(screen.getByRole('combobox', { name: 'algorithm' })).toHaveValue('')
    fireEvent.click(screen.getByRole('button', { name: '应用参数' }))
    await waitFor(() => expect(updateStudyStruct).toHaveBeenCalledWith('41', 'para', { expectedRevision: 7, values: {} }))
  })

  it('必填枚举为空时显示待选状态且不能应用参数', () => {
    const current = configuration({ status: 'collecting_inputs', inputs: [algorithmInput({
      structCard: { schemaRef: 'frames.para', fields: [algorithmField({ required: true, nullable: false })], values: {} },
    })] })
    render(<StudyConfigurationCard message={message(current)} notify={vi.fn()} />)

    const algorithm = screen.getByRole('combobox', { name: 'algorithm *' })
    expect(algorithm).toHaveValue('')
    const save = screen.getByRole('button', { name: '应用参数' })
    expect(save).toBeDisabled()
    fireEvent.change(algorithm, { target: { value: 'normal' } })
    expect(save).toBeEnabled()
    fireEvent.change(algorithm, { target: { value: '' } })
    expect(save).toBeDisabled()
    fireEvent.click(save)
    expect(updateStudyStruct).not.toHaveBeenCalled()
  })

  it.each(['collecting_inputs', 'ready_to_confirm'] as const)('在 %s 按目录隐藏并排除 never 字段且保留普通参数保存', async (status) => {
    const hidden = algorithmField({ required: true, card: { ...algorithmField().card!, visibleWhen: { state: 'never' }, enabledWhen: { state: 'never' } } })
    const current = configuration({ status, inputs: [algorithmInput({
      binding: { resourceId: 'resource-7', mapping: { baselineValues: { algorithm: 'normal', max_iter: 20 } } },
      structCard: { schemaRef: 'frames.para', fields: [hidden, card({ name: 'max_iter', dtype: { kind: 'primitive', name: 'u32' } })], values: { algorithm: 'newton', max_iter: 20 } },
    })] })
    vi.mocked(updateStudyStruct).mockResolvedValue({ ...current, revision: 8 })
    render(<StudyConfigurationCard message={message(current)} notify={vi.fn()} />)

    expect(screen.queryByLabelText(/algorithm/)).not.toBeInTheDocument()
    expect(screen.queryByText(/运行覆盖：algorithm/)).not.toBeInTheDocument()
    expect(screen.getByText('当前值来自参数模板；本次研究不会修改模板')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: '恢复默认' }))
    expect(screen.getByRole('button', { name: '应用参数' })).toBeEnabled()
    fireEvent.change(screen.getByLabelText('max_iter'), { target: { value: '30' } })
    fireEvent.click(screen.getByRole('button', { name: '应用参数' }))
    await waitFor(() => expect(updateStudyStruct).toHaveBeenCalledWith('41', 'para', { expectedRevision: 7, values: { max_iter: 30 } }))
  })

  it('待确认时仅保留普通参数及策略输入的编辑控件', () => {
    const ready = configuration({ status: 'ready_to_confirm', inputs: [
      algorithmInput(),
      { inputId: 'bus', alias: 'bus', kind: 'model', schemaRef: 'frames.bus', required: true, position: 1, binding: { modelTableName: 'bus' }, resourceOptions: [] },
      { inputId: 'profile', alias: 'profile', kind: 'data', schemaRef: 'frames.profile', required: true, position: 2, binding: { resourceId: 'resource-7' }, resourceOptions: [] },
      { inputId: 'strategy', alias: 'strategy', kind: 'data', schemaRef: 'frames.strategy', required: false, position: 34, binding: { resourceId: null }, resourceOptions: [{ resourceId: 'dr_strategy', displayName: '电压策略', alias: 'voltage_cap', contentHash: '0123456789abcdef', rowCount: 0 }] },
    ] })
    render(<StudyConfigurationCard message={message(ready)} notify={vi.fn()} />)

    expect(screen.getByLabelText('algorithm')).toBeInTheDocument()
    expect(screen.getByRole('combobox', { name: 'AOE 策略包' })).toBeInTheDocument()
    expect(screen.queryByText('已就绪')).not.toBeInTheDocument()
    expect(screen.queryByRole('button', { name: '确认文件' })).not.toBeInTheDocument()
    expect(screen.queryByRole('button', { name: '生成映射资源' })).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: '确认并生成脚本' })).toBeInTheDocument()
  })

  it.each(['confirmed', 'cancelled', 'invalidated'] as const)('在 %s 状态不允许编辑参数或确认研究', (status) => {
    render(<StudyConfigurationCard message={message(configuration({ status, inputs: [algorithmInput()] }))} notify={vi.fn()} />)

    expect(screen.queryByLabelText('algorithm')).not.toBeInTheDocument()
    expect(screen.queryByRole('button', { name: '应用参数' })).not.toBeInTheDocument()
    expect(screen.queryByRole('button', { name: '确认并生成脚本' })).not.toBeInTheDocument()
  })
})

it('does not replace a new configuration or notify when an older mutation finishes', async () => {
  let resolve!: (value: StudyConfigurationView) => void
  const notify=vi.fn()
  vi.mocked(selectStudyFacade).mockReturnValueOnce(new Promise(done=>{resolve=done}))
  const opened=render(<StudyConfigurationCard message={message(configuration())} notify={notify} />)
  fireEvent.click(screen.getByRole('button',{name:'选择此方法'}))
  opened.rerender(<StudyConfigurationCard message={message(configuration({id:42,revision:9}))} notify={notify} />)
  await act(async()=>resolve(configuration({id:41,revision:8,status:'collecting_inputs'})))
  expect(screen.getByText('修订 9 · 待选择方法')).toBeInTheDocument()
  expect(screen.getByRole('button',{name:'选择此方法'})).toBeEnabled()
  expect(notify).not.toHaveBeenCalled()
})

it('does not announce a workflow after its confirmation card unmounts', async () => {
  let resolve!: (value: Awaited<ReturnType<typeof confirmStudyConfiguration>>) => void
  const notify=vi.fn(),onWorkflowStarted=vi.fn()
  vi.mocked(confirmStudyConfiguration).mockReturnValueOnce(new Promise(done=>{resolve=done}))
  const opened=render(<StudyConfigurationCard message={message(configuration({status:'ready_to_confirm'}))} notify={notify} onWorkflowStarted={onWorkflowStarted} />)
  fireEvent.click(screen.getByRole('button',{name:'确认并生成脚本'}))
  opened.unmount()
  await act(async()=>resolve({} as Awaited<ReturnType<typeof confirmStudyConfiguration>>))
  expect(notify).not.toHaveBeenCalled()
  expect(onWorkflowStarted).not.toHaveBeenCalled()
})
