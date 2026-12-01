export function comparisonTargetLabels(value: {
  baselineRunId?: string | null
  candidateRunId?: string | null
  baselineDatasetId?: string | null
  candidateDatasetId?: string | null
}) {
  if (value.baselineDatasetId && value.candidateDatasetId) {
    return {
      baseline: `数据集 ${value.baselineDatasetId}`,
      candidate: `数据集 ${value.candidateDatasetId}`,
    }
  }
  return {
    baseline: `运行 ${value.baselineRunId ?? '未知'}`,
    candidate: `运行 ${value.candidateRunId ?? '未知'}`,
  }
}
