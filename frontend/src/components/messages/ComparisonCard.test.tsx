import { render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import type { ComparisonMessage } from '../../types'
import ComparisonCard from './ComparisonCard'

const handlers = {
  onOpenDataset: vi.fn(),
  onOpenComparison: vi.fn(),
  onRunScript: vi.fn(),
  notify: vi.fn(),
}

function message(targets: Pick<ComparisonMessage, 'baselineRunId' | 'candidateRunId' | 'baselineDatasetId' | 'candidateDatasetId'>): ComparisonMessage {
  return {
    id: 'm1',
    type: 'comparison',
    timestamp: '',
    comparisonId: '7',
    analysisRunId: '9',
    title: '比较',
    outputs: [],
    ...targets,
  }
}

describe('ComparisonCard targets', () => {
  it('renders run IDs for run-based comparisons', () => {
    render(<ComparisonCard message={message({ baselineRunId: '1', candidateRunId: '2', baselineDatasetId: null, candidateDatasetId: null })} handlers={handlers} />)
    expect(screen.getByText(/基准运行 1 · 候选运行 2/)).toBeInTheDocument()
  })

  it('renders dataset IDs for dataset-pair comparisons', () => {
    render(<ComparisonCard message={message({ baselineRunId: null, candidateRunId: null, baselineDatasetId: '11', candidateDatasetId: '12' })} handlers={handlers} />)
    expect(screen.getByText(/基准数据集 11 · 候选数据集 12/)).toBeInTheDocument()
  })
})
